use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::{hex32, Cursor, Outcome, Transaction, TrustedProfile, TX_DOMAIN};

const MAX_NAME: usize = 128;
const MAX_PAYLOAD: usize = 4096;
const MAX_MESSAGE: usize = TX_DOMAIN.len() + 2 * (8 + MAX_NAME) + 2 * 8 + 1 + 8 + MAX_PAYLOAD;
const ACCOUNT_LIMIT: usize = 8192;
const ACCOUNT_SLOTS: usize = 2 * ACCOUNT_LIMIT;
// A BRAU transaction takes at least 94 bytes, including its 64-byte ID.
const ID_SLOTS: usize = 262_144;
const _: () = assert!(ID_SLOTS > crate::MAX_EXPORT_BYTES as usize / 94);
const GENESIS: &[u8] = b"Genesis";
const REGISTRY: &[u8] = b"Registry";
const SYSTEM: &[u8] = b"System";
const REGISTRATION_PREFIX: &[u8] = b"register:v1:";

pub(super) fn valid_name(name: &[u8]) -> bool {
    if name.is_empty() || name.len() > MAX_NAME || matches!(name, GENESIS | REGISTRY | SYSTEM) {
        return false;
    }
    core::str::from_utf8(name)
        .is_ok_and(|name| name.trim() == name && !name.chars().any(char::is_control))
}

fn hash_name(hash: &mut Sha256, name: &[u8]) {
    hash.update((name.len() as u64).to_le_bytes());
    hash.update(name);
}

struct AccountEntry<'a> {
    name: &'a [u8],
    key: &'a [u8; 32],
    amount: &'a [u8; 8],
}

impl<'a> AccountEntry<'a> {
    fn read(input: &mut Cursor<'a>) -> Result<Self, Outcome> {
        Ok(Self {
            name: input.text()?,
            key: input.fixed()?,
            amount: input.fixed()?,
        })
    }
}

/// Validated genesis settings with the canonical commitment precomputed.
pub(super) struct Genesis<'a> {
    pub root: &'a [u8],
    accounts: Cursor<'a>,
    count: u32,
    digest: [u8; 64],
}

impl<'a> Genesis<'a> {
    pub fn parse(
        root: &'a [u8],
        authority_entries: Cursor<'a>,
        authority_count: u32,
        input: &mut Cursor<'a>,
    ) -> Result<Self, Outcome> {
        let mut digest = Sha256::new();
        digest.update(b"blockrock.genesis.v1");
        hash_name(&mut digest, root);
        digest.update(u64::from(authority_count).to_le_bytes());
        let mut entries = authority_entries;
        let mut root_found = false;
        for _ in 0..authority_count {
            let name = entries.sized()?;
            root_found |= name == root;
            hash_name(&mut digest, name);
            digest.update(entries.fixed::<32>()?);
        }
        if !root_found {
            return Err(Outcome::Genesis);
        }

        let count = input.u32()?;
        let accounts = *input;
        digest.update(u64::from(count).to_le_bytes());
        let mut entries = authority_entries;
        let mut authorities = (0..authority_count).map(|_| {
            let name = entries.sized()?;
            entries.fixed::<32>()?;
            Ok::<_, Outcome>(name)
        });
        // Merge the already sorted names to reject account/authority overlap.
        let mut authority = authorities.next().transpose()?;
        let mut previous_name = None;
        for _ in 0..count {
            let account = AccountEntry::read(input)?;
            let key = VerifyingKey::from_bytes(account.key).map_err(|_| Outcome::Genesis)?;
            if !valid_name(account.name)
                || key.is_weak()
                || previous_name.is_some_and(|previous| previous >= account.name)
            {
                return Err(Outcome::Genesis);
            }
            while authority.is_some_and(|name| name < account.name) {
                authority = authorities.next().transpose()?;
            }
            if authority == Some(account.name) {
                return Err(Outcome::Genesis);
            }
            previous_name = Some(account.name);
            hash_name(&mut digest, account.name);
            digest.update(account.key);
            digest.update(account.amount);
        }

        Ok(Self {
            root,
            accounts,
            count,
            digest: hex32(&digest.finalize()),
        })
    }

    pub fn check_record(&self, transaction: &Transaction<'_>) -> Result<(), Outcome> {
        if transaction.sender != GENESIS
            || transaction.receiver != GENESIS
            || transaction.amount != &[0; 8]
            || transaction.nonce != &[0; 8]
            || transaction.signature.is_some()
            || transaction.payload != Some(&self.digest)
        {
            return Err(Outcome::Genesis);
        }
        transaction.check_id().map_err(|_| Outcome::Genesis)?;
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Account {
    // An empty name marks an unused slot. A genesis name points into BRPF,
    // a name registered by a transaction points into BRAU.
    name_offset: u32,
    name_len: u32,
    active_at: u32,
    key: [u8; 32],
    balance: u64,
    nonce: u64,
}

impl Account {
    const EMPTY: Self = Self {
        name_offset: 0,
        name_len: 0,
        active_at: 0,
        key: [0; 32],
        balance: 0,
        nonce: 0,
    };
}

/// Fixed-capacity scratch space. Place it in static storage on the guest.
pub struct ReplayWorkspace {
    accounts: [Account; ACCOUNT_SLOTS],
    ids: [u32; ID_SLOTS],
}

impl ReplayWorkspace {
    pub const fn new() -> Self {
        Self {
            accounts: [Account::EMPTY; ACCOUNT_SLOTS],
            ids: [0; ID_SLOTS],
        }
    }
}

impl Default for ReplayWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) struct Replay<'a, 'work> {
    export: &'a [u8],
    genesis: &'work Genesis<'a>,
    work: &'work mut ReplayWorkspace,
    accounts_used: usize,
}

impl<'a, 'work> Replay<'a, 'work> {
    pub fn new(
        export: &'a [u8],
        genesis: &'work Genesis<'a>,
        work: &'work mut ReplayWorkspace,
    ) -> Self {
        // Old offsets must never be dereferenced with a new pair of inputs.
        work.accounts.fill(Account::EMPTY);
        work.ids.fill(0);
        Self {
            export,
            genesis,
            work,
            accounts_used: 0,
        }
    }

    pub fn seed(&mut self) -> Result<(), Outcome> {
        if self.genesis.count as usize > ACCOUNT_LIMIT {
            return Err(Outcome::AccountLimit);
        }
        let mut input = self.genesis.accounts;
        for _ in 0..self.genesis.count {
            let entry = AccountEntry::read(&mut input)?;
            let slot = self.account_slot(entry.name);
            self.insert_account(
                slot,
                entry.name,
                *entry.key,
                u64::from_le_bytes(*entry.amount),
                0,
            )?;
        }
        Ok(())
    }

    fn name_source(&self, active_at: u32) -> &'a [u8] {
        if active_at == 0 {
            self.genesis.accounts.0
        } else {
            self.export
        }
    }

    // Returns the matching account slot or the first empty slot.
    fn account_slot(&self, name: &[u8]) -> usize {
        let hash = Sha256::digest(name);
        let mut slot = table_start(&hash, ACCOUNT_SLOTS);
        loop {
            let entry = &self.work.accounts[slot];
            if entry.name_len == 0 {
                return slot;
            }
            let start = entry.name_offset as usize;
            if self.name_source(entry.active_at)[start..start + entry.name_len as usize] == *name {
                return slot;
            }
            slot = (slot + 1) & (ACCOUNT_SLOTS - 1);
        }
    }

    fn insert_account(
        &mut self,
        slot: usize,
        name: &[u8],
        key: [u8; 32],
        balance: u64,
        active_at: u32,
    ) -> Result<(), Outcome> {
        if self.accounts_used == ACCOUNT_LIMIT {
            return Err(Outcome::AccountLimit);
        }
        let source = self.name_source(active_at);
        self.work.accounts[slot] = Account {
            name_offset: (name.as_ptr() as usize - source.as_ptr() as usize) as u32,
            name_len: name.len() as u32,
            active_at,
            key,
            balance,
            nonce: 0,
        };
        self.accounts_used += 1;
        Ok(())
    }

    fn active_account(&self, name: &[u8], position: u32) -> Option<usize> {
        let slot = self.account_slot(name);
        let account = &self.work.accounts[slot];
        (account.name_len != 0 && account.active_at <= position).then_some(slot)
    }

    fn remember_id(&mut self, id: &[u8], digest: &[u8; 32]) -> Result<(), Outcome> {
        let mut slot = table_start(digest, ID_SLOTS);
        for _ in 0..ID_SLOTS {
            let previous = self.work.ids[slot] as usize;
            if previous == 0 {
                self.work.ids[slot] = (id.as_ptr() as usize - self.export.as_ptr() as usize) as u32;
                return Ok(());
            }
            if self.export[previous..previous + 64] == *id {
                return Err(Outcome::DuplicateTransaction);
            }
            slot = (slot + 1) & (ID_SLOTS - 1);
        }
        Err(Outcome::TransactionLimit)
    }

    pub fn apply(
        &mut self,
        profile: &TrustedProfile<'_>,
        tx: &Transaction<'a>,
        digest: &[u8; 32],
        position: u32,
    ) -> Result<(), Outcome> {
        if tx
            .payload
            .is_some_and(|payload| payload.len() > MAX_PAYLOAD)
        {
            return Err(Outcome::PayloadTooLarge);
        }
        self.remember_id(tx.id, digest)?;
        if tx.receiver == REGISTRY {
            return self.register(profile, tx, position);
        }

        let receiver = self
            .active_account(tx.receiver, position)
            .ok_or(Outcome::UnknownReceiver)?;
        let amount = u64::from_le_bytes(*tx.amount);
        if tx.sender != SYSTEM {
            let sender = self
                .active_account(tx.sender, position)
                .ok_or(Outcome::UnknownSender)?;
            let account = &mut self.work.accounts[sender];
            let key =
                VerifyingKey::from_bytes(&account.key).map_err(|_| Outcome::InvalidSignature)?;
            check_signature(tx, &key, VerifyingKey::verify)?;
            if u64::from_le_bytes(*tx.nonce) != account.nonce {
                return Err(Outcome::InvalidNonce);
            }
            account.balance = account
                .balance
                .checked_sub(amount)
                .ok_or(Outcome::InsufficientFunds)?;
            account.nonce = account.nonce.checked_add(1).ok_or(Outcome::NonceOverflow)?;
        }
        let balance = &mut self.work.accounts[receiver].balance;
        *balance = balance
            .checked_add(amount)
            .ok_or(Outcome::BalanceOverflow)?;
        Ok(())
    }

    fn register(
        &mut self,
        profile: &TrustedProfile<'_>,
        tx: &Transaction<'a>,
        position: u32,
    ) -> Result<(), Outcome> {
        if !valid_name(tx.sender)
            || profile.authority_key(tx.sender).is_ok()
            || tx.amount != &[0; 8]
            || tx.nonce != &[0; 8]
        {
            return Err(Outcome::InvalidRegistration);
        }
        let slot = self.account_slot(tx.sender);
        let account = &self.work.accounts[slot];
        if account.name_len != 0 && account.active_at <= position {
            return Err(Outcome::AccountAlreadyRegistered);
        }
        let bytes = tx
            .payload
            .and_then(|payload| payload.strip_prefix(REGISTRATION_PREFIX))
            .and_then(decode_key)
            .ok_or(Outcome::InvalidRegistration)?;
        let key = VerifyingKey::from_bytes(&bytes).map_err(|_| Outcome::InvalidRegistration)?;
        check_signature(tx, &key, VerifyingKey::verify_strict)?;
        if account.name_len != 0 {
            return Err(Outcome::AccountAlreadyRegistered);
        }
        self.insert_account(slot, tx.sender, bytes, 0, position + 1)
    }
}

fn table_start(hash: &[u8], slots: usize) -> usize {
    u32::from_le_bytes(*hash.first_chunk().expect("32-byte digest")) as usize & (slots - 1)
}

fn decode_key(hex: &[u8]) -> Option<[u8; 32]> {
    fn digit(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        }
    }

    let hex: &[u8; 64] = hex.try_into().ok()?;
    let mut key = [0; 32];
    for (byte, &[high, low]) in key.iter_mut().zip(hex.as_chunks::<2>().0) {
        *byte = (digit(high)? << 4) | digit(low)?;
    }
    Some(key)
}

fn check_signature(
    tx: &Transaction<'_>,
    key: &VerifyingKey,
    verify: impl FnOnce(&VerifyingKey, &[u8], &Signature) -> Result<(), ed25519_dalek::SignatureError>,
) -> Result<(), Outcome> {
    let signature = tx.signature.ok_or(Outcome::InvalidSignature)?;
    // Called only for a valid registration or two registered names, after the
    // payload limit check. The canonical message always fits this buffer.
    let mut message = [0; MAX_MESSAGE];
    let mut len = 0;
    tx.signing_bytes(|bytes| {
        message[len..len + bytes.len()].copy_from_slice(bytes);
        len += bytes.len();
    });
    verify(key, &message[..len], &Signature::from_bytes(signature))
        .map_err(|_| Outcome::InvalidSignature)
}
