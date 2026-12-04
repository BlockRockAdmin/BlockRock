#![no_std]

use blake2::{Blake2b512, Digest};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::Sha256;

mod replay;

pub use replay::ReplayWorkspace;
use replay::{Genesis, Replay};

const MAX_EXPORT_BYTES: u32 = 16 * 1024 * 1024;
const MAX_BLOCKS: u32 = 10_000;
const VERSION: [u8; 2] = 1u16.to_le_bytes();
const BLOCK_DOMAIN: &[u8; 18] = b"blockrock.block.v1";
const TX_DOMAIN: &[u8] = b"blockrock.transaction.v1";

macro_rules! outcomes {
    ($($variant:ident : $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Outcome { $($variant),+ }

        impl Outcome {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $name),+ }
            }
        }
    };
}

outcomes! {
    Ok: "ok",
    ExportLimit: "export_limit",
    EmptyInput: "empty_input",
    Magic: "magic",
    Version: "version",
    EmptyChain: "empty_chain",
    BlockLimit: "block_limit",
    LengthLimit: "length_limit",
    Truncated: "truncated",
    Utf8: "utf8",
    OptionTag: "option_tag",
    RecordTrailing: "record_trailing",
    TrailingBytes: "trailing_bytes",
    Index: "index",
    Link: "link",
    Hash: "hash",
    Genesis: "genesis",
    Authority: "authority",
    MissingSeal: "missing_seal",
    Seal: "seal",
    TransactionId: "transaction_id",
    PayloadTooLarge: "payload_too_large",
    DuplicateTransaction: "duplicate_transaction",
    InvalidRegistration: "invalid_registration",
    AccountAlreadyRegistered: "account_already_registered",
    UnknownReceiver: "unknown_receiver",
    UnknownSender: "unknown_sender",
    InvalidSignature: "invalid_signature",
    InvalidNonce: "invalid_nonce",
    InsufficientFunds: "insufficient_funds",
    NonceOverflow: "nonce_overflow",
    BalanceOverflow: "balance_overflow",
    AccountLimit: "account_limit",
    TransactionLimit: "transaction_limit",
    TipHeight: "tip_height",
    TipHash: "tip_hash",
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AuditResult {
    pub outcome: Outcome,
    pub block_index: Option<u32>,
    /// Number of records verified before the first failure, or the full count on success.
    pub blocks: u32,
}

#[derive(Clone, Copy)]
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn read(&mut self, len: usize) -> Result<&'a [u8], Outcome> {
        let (value, rest) = self.0.split_at_checked(len).ok_or(Outcome::Truncated)?;
        self.0 = rest;
        Ok(value)
    }

    fn fixed<const N: usize>(&mut self) -> Result<&'a [u8; N], Outcome> {
        let (value, rest) = self.0.split_first_chunk().ok_or(Outcome::Truncated)?;
        self.0 = rest;
        Ok(value)
    }

    fn u32(&mut self) -> Result<u32, Outcome> {
        Ok(u32::from_le_bytes(*self.fixed()?))
    }

    fn sized(&mut self) -> Result<&'a [u8], Outcome> {
        let len = self.u32()?;
        if len > MAX_EXPORT_BYTES {
            return Err(Outcome::LengthLimit);
        }
        self.read(len as usize)
    }

    fn text(&mut self) -> Result<&'a [u8], Outcome> {
        let bytes = self.sized()?;
        core::str::from_utf8(bytes).map_err(|_| Outcome::Utf8)?;
        Ok(bytes)
    }

    fn optional<T>(
        &mut self,
        value: impl FnOnce(&mut Self) -> Result<T, Outcome>,
    ) -> Result<Option<T>, Outcome> {
        match self.fixed::<1>()?[0] {
            0 => Ok(None),
            1 => value(self).map(Some),
            _ => Err(Outcome::OptionTag),
        }
    }

    fn version(&mut self, magic: &[u8; 4]) -> Result<&'a [u8; 2], Outcome> {
        if self.fixed::<4>()? != magic {
            return Err(Outcome::Magic);
        }
        self.fixed()
    }

    fn end(self, outcome: Outcome) -> Result<(), Outcome> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(outcome)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidProfile;

struct Checkpoint<'a> {
    height: u32,
    hash: &'a [u8; 32],
}

/// Validated view of a BRPF v1 or v2 profile supplied independently of the export.
pub struct TrustedProfile<'a> {
    trust: Trust<'a>,
    authorities: Cursor<'a>,
    authority_count: u32,
    tip: Option<Checkpoint<'a>>,
}

enum Trust<'a> {
    Hash(&'a [u8; 32]),
    Replay(Genesis<'a>),
}

impl<'a> TrustedProfile<'a> {
    pub fn from_brpf(bytes: &'a [u8]) -> Result<Self, InvalidProfile> {
        Self::parse(Cursor(bytes)).map_err(|_| InvalidProfile)
    }

    fn parse(mut input: Cursor<'a>) -> Result<Self, Outcome> {
        let (hash, root) = match input.version(b"BRPF")? {
            &VERSION => (Some(input.fixed()?), None),
            [2, 0] if input.0.len() + 6 <= MAX_EXPORT_BYTES as usize => (None, Some(input.text()?)),
            _ => return Err(Outcome::Version),
        };
        let authority_count = input.u32()?;
        let authorities = input;
        let mut previous_name = None;
        for _ in 0..authority_count {
            let name = input.text()?;
            let key = VerifyingKey::from_bytes(input.fixed()?).map_err(|_| Outcome::Authority)?;
            if previous_name.is_some_and(|previous| previous >= name)
                || (root.is_some() && (!replay::valid_name(name) || key.is_weak()))
            {
                return Err(Outcome::Authority);
            }
            previous_name = Some(name);
        }
        let trust = match (hash, root) {
            (Some(hash), _) => Trust::Hash(hash),
            (_, Some(root)) => Trust::Replay(Genesis::parse(
                root,
                authorities,
                authority_count,
                &mut input,
            )?),
            _ => unreachable!(),
        };
        let tip = input.optional(|cursor| {
            let height = cursor.u32()?;
            if height >= MAX_BLOCKS {
                return Err(Outcome::TipHeight);
            }
            Ok(Checkpoint {
                height,
                hash: cursor.fixed()?,
            })
        })?;
        input.end(Outcome::TrailingBytes)?;

        Ok(Self {
            trust,
            authorities,
            authority_count,
            tip,
        })
    }

    fn authority_key(&self, authority: &[u8]) -> Result<&[u8; 32], Outcome> {
        let mut entries = self.authorities;
        for _ in 0..self.authority_count {
            // The profile already checked UTF-8, ordering and public keys.
            let name = entries.sized()?;
            let public_key = entries.fixed()?;
            match name.cmp(authority) {
                core::cmp::Ordering::Less => {}
                core::cmp::Ordering::Equal => {
                    return Ok(public_key);
                }
                core::cmp::Ordering::Greater => break,
            }
        }
        Err(Outcome::Authority)
    }
}

struct Transaction<'a> {
    id: &'a [u8],
    sender: &'a [u8],
    receiver: &'a [u8],
    amount: &'a [u8; 8],
    nonce: &'a [u8; 8],
    payload: Option<&'a [u8]>,
    signature: Option<&'a [u8; 64]>,
}

impl<'a> Transaction<'a> {
    fn read(block: &mut Cursor<'a>) -> Result<Self, Outcome> {
        let mut record = Cursor(block.sized()?);
        let fields = Self {
            id: record.text()?,
            sender: record.text()?,
            receiver: record.text()?,
            amount: record.fixed()?,
            nonce: record.fixed()?,
            payload: record.optional(Cursor::text)?,
            signature: record.optional(Cursor::fixed)?,
        };
        record.end(Outcome::RecordTrailing)?;
        Ok(fields)
    }

    fn hash_into(&self, hasher: &mut Blake2b512) {
        hasher.update(self.id);
        hasher.update(self.sender);
        hasher.update(self.receiver);
        hasher.update(self.amount);
        hasher.update(self.nonce);
        if let Some(signature) = self.signature {
            hasher.update(signature);
        }
    }

    fn signing_bytes(&self, mut write: impl FnMut(&[u8])) {
        write(TX_DOMAIN);
        for field in [self.sender, self.receiver] {
            write(&(field.len() as u64).to_le_bytes());
            write(field);
        }
        write(self.amount);
        write(self.nonce);
        if let Some(payload) = self.payload {
            write(&[1]);
            write(&(payload.len() as u64).to_le_bytes());
            write(payload);
        }
    }

    fn check_id(&self) -> Result<[u8; 32], Outcome> {
        let mut hasher = Sha256::new();
        self.signing_bytes(|bytes| hasher.update(bytes));
        let digest = hasher.finalize();
        if self.id != hex32(&digest) {
            return Err(Outcome::TransactionId);
        }
        Ok(digest.into())
    }
}

fn hex32(bytes: &[u8]) -> [u8; 64] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = [0; 64];
    let (pairs, _) = result.as_chunks_mut::<2>();
    for (&byte, pair) in bytes.iter().zip(pairs) {
        pair[0] = HEX[(byte >> 4) as usize];
        pair[1] = HEX[(byte & 15) as usize];
    }
    result
}

fn check_block<'a>(
    bytes: &'a [u8],
    position: u32,
    expected_previous: &[u8],
    profile: &TrustedProfile<'a>,
    replay: &mut Option<Replay<'a, '_>>,
) -> Result<&'a [u8], Outcome> {
    let mut record = Cursor(bytes);
    let index = record.fixed::<4>()?;
    let timestamp = record.fixed::<8>()?;
    let count = record.u32()?;

    // Validate the entire wire record before checking consensus. Keep a cursor
    // to the transactions so they can be read again with constant memory.
    let transactions = record;
    for _ in 0..count {
        Transaction::read(&mut record)?;
    }
    let authority = record.text()?;
    let previous_hash = record.text()?;
    let hash = record.text()?;
    let seal = record.optional(Cursor::fixed::<64>)?;
    record.end(Outcome::RecordTrailing)?;

    if u32::from_le_bytes(*index) != position {
        return Err(Outcome::Index);
    }
    if previous_hash != expected_previous {
        return Err(Outcome::Link);
    }

    let mut hasher = Blake2b512::new();
    hasher.update(index);
    hasher.update(timestamp);
    let mut tx = transactions;
    for _ in 0..count {
        Transaction::read(&mut tx)?.hash_into(&mut hasher);
    }
    hasher.update(previous_hash);
    hasher.update(authority);
    let hash_hex = hex32(&hasher.finalize()[..32]);
    if hash != hash_hex {
        return Err(Outcome::Hash);
    }

    let mut tx = transactions;
    if position == 0 {
        match &profile.trust {
            Trust::Hash(genesis) if hash_hex != hex32(*genesis) => return Err(Outcome::Genesis),
            Trust::Replay(genesis) => {
                if timestamp != &[0; 8] || count != 1 || authority != genesis.root || seal.is_some()
                {
                    return Err(Outcome::Genesis);
                }
                genesis.check_record(&Transaction::read(&mut tx)?)?;
                replay.as_mut().expect("BRPF v2 replay").seed()?;
                return Ok(hash);
            }
            Trust::Hash(_) => {}
        }
    } else {
        let key = VerifyingKey::from_bytes(profile.authority_key(authority)?)
            .map_err(|_| Outcome::Authority)?;
        let seal = seal.ok_or(Outcome::MissingSeal)?;
        let mut message = [0; BLOCK_DOMAIN.len() + 64];
        message[..BLOCK_DOMAIN.len()].copy_from_slice(BLOCK_DOMAIN);
        message[BLOCK_DOMAIN.len()..].copy_from_slice(&hash_hex);
        key.verify(&message, &Signature::from_bytes(seal))
            .map_err(|_| Outcome::Seal)?;
    }

    for _ in 0..count {
        let transaction = Transaction::read(&mut tx)?;
        let digest = transaction.check_id()?;
        if let Some(replay) = replay {
            replay.apply(profile, &transaction, &digest, position)?;
        }
    }
    Ok(hash)
}

/// Audits one BRAU v1 export against a validated v1 or v2 profile.
pub fn verify(
    bytes: &[u8],
    profile: &TrustedProfile<'_>,
    workspace: &mut ReplayWorkspace,
) -> AuditResult {
    let mut blocks = 0;
    let mut block_index = None;
    let outcome = (|| {
        if bytes.len() > MAX_EXPORT_BYTES as usize {
            return Err(Outcome::ExportLimit);
        }
        if bytes.is_empty() {
            return Err(Outcome::EmptyInput);
        }
        let mut input = Cursor(bytes);
        if input.version(b"BRAU")? != &VERSION {
            return Err(Outcome::Version);
        }
        let count = input.u32()?;
        match count {
            0 => return Err(Outcome::EmptyChain),
            1..=MAX_BLOCKS => {}
            _ => return Err(Outcome::BlockLimit),
        }

        let mut replay = match &profile.trust {
            Trust::Hash(_) => None,
            Trust::Replay(genesis) => Some(Replay::new(bytes, genesis, workspace)),
        };
        let mut previous_hash: &[u8] = b"0";
        for position in 0..count {
            block_index = Some(position);
            previous_hash = check_block(
                input.sized()?,
                position,
                previous_hash,
                profile,
                &mut replay,
            )?;
            blocks += 1;
        }
        block_index = None;
        input.end(Outcome::TrailingBytes)?;
        if let Some(tip) = &profile.tip {
            if tip.height != count - 1 {
                return Err(Outcome::TipHeight);
            }
            if previous_hash != hex32(tip.hash) {
                return Err(Outcome::TipHash);
            }
        }
        Ok(())
    })();

    AuditResult {
        outcome: outcome.err().unwrap_or(Outcome::Ok),
        block_index,
        blocks,
    }
}
