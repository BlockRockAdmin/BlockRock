use super::block::Block;
use super::genesis::valid_name;
use super::mempool::Mempool;
use super::transaction::{Amount, Transaction, MAX_PAYLOAD_BYTES, REGISTRATION_PREFIX};
use ed25519_dalek::{SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

pub use super::genesis::{GenesisConfig, MINT_ACCOUNT};

const CHAIN_FILE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub enum ChainError {
    UnauthorizedAuthority(String),
    AuthorityKeyMismatch(String),
    UnsealedBlock(u32),
    InvalidSeal(u32),
    WrongIndex {
        expected: u32,
        found: u32,
    },
    BrokenLink(u32),
    CorruptedHash(u32),
    GenesisMismatch,
    InvalidGenesis(String),
    UnknownReceiver(String),
    InvalidRegistration(String),
    AccountAlreadyRegistered(String),
    NonceOverflow(String),
    DuplicateTransaction(String),
    TamperedTransaction(String),
    ReservedSender(String),
    UnknownSender(String),
    InvalidSignature(String),
    InvalidNonce {
        sender: String,
        expected: u64,
        found: u64,
    },
    InsufficientFunds {
        sender: String,
        balance: Amount,
        amount: Amount,
    },
    BalanceOverflow(String),
    /// Il dato allegato supera [`MAX_PAYLOAD_BYTES`]. Una transazione entra in
    /// catena per sempre: il tetto e' una regola di consenso, non una cortesia
    /// dell'API, quindi vale anche per i blocchi che arrivano dai peer.
    PayloadTooLarge {
        id: String,
        size: usize,
        max: usize,
    },
    /// Il mempool ha gia' in attesa tutti i byte che e' disposto a tenere.
    MempoolFull {
        queued: usize,
        max: usize,
    },
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ChainError::UnauthorizedAuthority(name) => {
                write!(f, "'{}' is not an authorized authority", name)
            }
            ChainError::AuthorityKeyMismatch(name) => {
                write!(
                    f,
                    "signing key does not match the key registered for '{}'",
                    name
                )
            }
            ChainError::UnsealedBlock(index) => write!(f, "block {} carries no seal", index),
            ChainError::InvalidSeal(index) => write!(f, "block {} has an invalid seal", index),
            ChainError::WrongIndex { expected, found } => {
                write!(f, "expected block index {}, found {}", expected, found)
            }
            ChainError::BrokenLink(index) => {
                write!(f, "block {} does not link to the previous hash", index)
            }
            ChainError::CorruptedHash(index) => {
                write!(f, "block {} hash does not match its content", index)
            }
            ChainError::GenesisMismatch => {
                write!(f, "genesis block does not match local configuration")
            }
            ChainError::InvalidGenesis(message) => write!(f, "invalid genesis: {message}"),
            ChainError::UnknownReceiver(name) => write!(f, "unknown recipient '{name}'"),
            ChainError::InvalidRegistration(name) => write!(f, "invalid registration for '{name}'"),
            ChainError::AccountAlreadyRegistered(name) => {
                write!(f, "'{name}' is already registered")
            }
            ChainError::NonceOverflow(name) => write!(f, "nonce overflow for '{name}'"),
            ChainError::DuplicateTransaction(id) => {
                write!(f, "transaction {} is already on chain", id)
            }
            ChainError::TamperedTransaction(id) => {
                write!(f, "transaction {} id does not match its content", id)
            }
            ChainError::ReservedSender(sender) => {
                write!(f, "'{}' mints value and cannot enter the mempool", sender)
            }
            ChainError::UnknownSender(sender) => {
                write!(f, "no public key registered for '{}'", sender)
            }
            ChainError::InvalidSignature(id) => {
                write!(f, "transaction {} has an invalid signature", id)
            }
            ChainError::InvalidNonce {
                sender,
                expected,
                found,
            } => write!(
                f,
                "'{}' expected nonce {}, found {}",
                sender, expected, found
            ),
            ChainError::PayloadTooLarge { id, size, max } => write!(
                f,
                "transaction '{}' carries {} bytes of payload, more than the {} allowed",
                id, size, max
            ),
            ChainError::MempoolFull { queued, max } => write!(
                f,
                "mempool is full: {} bytes queued, limit is {}",
                queued, max
            ),
            ChainError::InsufficientFunds {
                sender,
                balance,
                amount,
            } => write!(
                f,
                "'{}' holds {} but tried to send {}",
                sender, balance, amount
            ),
            ChainError::BalanceOverflow(account) => write!(f, "balance overflow for '{}'", account),
        }
    }
}

impl std::error::Error for ChainError {}

/// Accounts derived by replaying blocks over the initial allocation.
#[derive(Debug, Clone, Default)]
struct LedgerState {
    balances: HashMap<String, Amount>,
    nonces: HashMap<String, u64>,
    public_keys: HashMap<String, VerifyingKey>,
}

impl LedgerState {
    fn from_genesis(genesis: &GenesisConfig) -> Self {
        let mut state = Self::default();
        for (name, &(key, amount)) in genesis.accounts() {
            state.insert_account(name.clone(), key, amount);
        }
        state
    }

    fn insert_account(&mut self, name: String, key: VerifyingKey, amount: Amount) {
        self.public_keys.insert(name.clone(), key);
        self.balances.insert(name, amount);
    }

    fn check_receiver(&self, receiver: &str) -> Result<(), ChainError> {
        if self.public_keys.contains_key(receiver) {
            Ok(())
        } else {
            Err(ChainError::UnknownReceiver(receiver.to_owned()))
        }
    }

    fn check_signature(&self, tx: &Transaction) -> Result<(), ChainError> {
        let key = self
            .public_keys
            .get(&tx.sender)
            .ok_or_else(|| ChainError::UnknownSender(tx.sender.clone()))?;
        if tx.verify(key) {
            Ok(())
        } else {
            Err(ChainError::InvalidSignature(tx.id.clone()))
        }
    }

    fn registration_key(
        &self,
        genesis: &GenesisConfig,
        tx: &Transaction,
    ) -> Result<VerifyingKey, ChainError> {
        let invalid = || ChainError::InvalidRegistration(tx.sender.clone());
        if !valid_name(&tx.sender)
            || genesis.authorities().contains_key(&tx.sender)
            || tx.amount != 0
            || tx.nonce != 0
        {
            return Err(invalid());
        }
        if self.public_keys.contains_key(&tx.sender) {
            return Err(ChainError::AccountAlreadyRegistered(tx.sender.clone()));
        }
        let hex = tx
            .payload
            .as_deref()
            .and_then(|payload| payload.strip_prefix(REGISTRATION_PREFIX))
            .ok_or_else(invalid)?;
        let mut bytes = [0; 32];
        hex::decode_to_slice(hex, &mut bytes).map_err(|_| invalid())?;
        if hex != hex::encode(bytes) {
            return Err(invalid());
        }
        let key = VerifyingKey::from_bytes(&bytes).map_err(|_| invalid())?;
        let signature = tx
            .signature
            .as_ref()
            .ok_or_else(|| ChainError::InvalidSignature(tx.id.clone()))?;
        key.verify_strict(&tx.signing_payload(), signature)
            .map_err(|_| ChainError::InvalidSignature(tx.id.clone()))?;
        Ok(key)
    }
}

#[derive(Debug, Clone)]
pub struct Blockchain {
    genesis: GenesisConfig,
    blocks: Vec<Block>,
    state: LedgerState,
    transaction_index: HashMap<String, (usize, usize)>,
    mempool: Mempool,
}

#[derive(Serialize, Deserialize)]
struct ChainFile<B> {
    version: u32,
    blocks: B,
}

impl Blockchain {
    pub fn new(genesis: GenesisConfig) -> Self {
        Self {
            blocks: vec![genesis.block()],
            state: LedgerState::from_genesis(&genesis),
            genesis,
            transaction_index: HashMap::new(),
            mempool: Mempool::new(),
        }
    }

    pub fn genesis_config(&self) -> &GenesisConfig {
        &self.genesis
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn authority_key(&self, name: &str) -> Option<&VerifyingKey> {
        self.genesis.authorities().get(name)
    }

    pub fn public_key(&self, name: &str) -> Option<&VerifyingKey> {
        self.state.public_keys.get(name)
    }

    pub fn pending_transactions(&self) -> impl Iterator<Item = &Transaction> {
        self.mempool.pending_transactions()
    }

    /// Nonce the next transaction from `account` must carry.
    pub fn next_nonce(&self, account: &str) -> u64 {
        self.state.nonces.get(account).copied().unwrap_or(0)
    }

    pub fn balance_of(&self, account: &str) -> Amount {
        self.state.balances.get(account).copied().unwrap_or(0)
    }

    pub fn genesis_hash(&self) -> Option<&str> {
        self.blocks.first().map(|block| block.hash.as_str())
    }

    /// Validates `transaction` and adds it to the mempool. The transaction is
    /// **not** immediately sealed into a block; call [`seal_mempool`] to batch
    /// pending transactions into the next block.
    pub fn queue_transaction(&mut self, transaction: Transaction) -> Result<String, ChainError> {
        check_transaction_content(&transaction)?;
        if transaction.is_registration() {
            self.state.registration_key(&self.genesis, &transaction)?;
        } else {
            self.state.check_receiver(&transaction.receiver)?;
            if transaction.sender == MINT_ACCOUNT {
                return Err(ChainError::ReservedSender(transaction.sender));
            }
            self.state.check_signature(&transaction)?;
        }
        let tx_exists = self.transaction_index.contains_key(&transaction.id);
        self.mempool.queue(
            transaction,
            &self.state.balances,
            &self.state.nonces,
            tx_exists,
        )
    }

    /// Returns the number of transactions currently waiting in the mempool.
    pub fn pending_count(&self) -> usize {
        self.mempool.len()
    }

    /// Byte di transazioni in attesa.
    pub fn pending_weight(&self) -> usize {
        self.mempool.weight()
    }

    /// `true` quando il mempool e' abbastanza pieno da valere un blocco subito.
    /// Sotto questa soglia si lascia fare al tick periodico: e' li' che il
    /// batching produce blocchi con piu' di una transazione dentro.
    pub fn is_worth_sealing(&self) -> bool {
        self.mempool.is_worth_sealing()
    }

    /// Drains the mempool and seals all pending transactions into a new block.
    /// Returns the block index, or `None` if the mempool was empty.
    pub fn seal_mempool(
        &mut self,
        authority: &str,
        signing_key: &SigningKey,
    ) -> Result<Option<u32>, ChainError> {
        let pending_before = self.mempool.clone();
        let transactions = self.mempool.drain();
        if transactions.is_empty() {
            return Ok(None);
        }
        match self.add_block(transactions, authority, signing_key) {
            Ok(index) => Ok(Some(index)),
            Err(error) => {
                // A failed seal did not commit a block: the caller must be
                // able to retry without losing accepted transactions.
                self.mempool = pending_before;
                Err(error)
            }
        }
    }

    /// Seals `transactions` into a new block. The signing key must belong to an
    /// authorized authority, which is what makes this proof of authority.
    pub fn add_block(
        &mut self,
        transactions: Vec<Transaction>,
        authority: &str,
        signing_key: &SigningKey,
    ) -> Result<u32, ChainError> {
        let registered = self
            .authority_key(authority)
            .ok_or_else(|| ChainError::UnauthorizedAuthority(authority.to_string()))?;
        if registered != &signing_key.verifying_key() {
            return Err(ChainError::AuthorityKeyMismatch(authority.to_string()));
        }

        let index = self.blocks.len() as u32;
        let previous_hash = self.last_hash();
        let block = Block::sealed(
            index,
            transactions,
            previous_hash,
            authority.to_string(),
            signing_key,
        );
        self.try_append_block(block)?;
        Ok(index)
    }

    /// Validates a block produced elsewhere (typically received from a peer)
    /// and appends it to the tip.
    pub fn try_append_block(&mut self, block: Block) -> Result<(), ChainError> {
        let expected_index = self.blocks.len() as u32;
        let previous_hash = self.last_hash();
        let mut state = self.state.clone();
        let mut seen: HashSet<String> = self.transaction_index.keys().cloned().collect();

        verify_block(
            &self.genesis,
            &block,
            expected_index,
            &previous_hash,
            &mut state,
            &mut seen,
        )?;

        self.commit_block(block, state);
        Ok(())
    }

    /// Adopts a peer's chain when it is longer, shares our genesis and is
    /// valid from block 0. Returns whether the local chain was replaced.
    pub fn try_adopt_chain(&mut self, blocks: Vec<Block>) -> Result<bool, ChainError> {
        if blocks.len() <= self.blocks.len() {
            return Ok(false);
        }
        let state = self.replay(&blocks)?;
        self.blocks = blocks;
        self.state = state;
        self.rebuild_transaction_index();
        self.reconcile_mempool();
        Ok(true)
    }

    pub fn get_blocks(&self) -> Vec<Block> {
        self.blocks.clone()
    }

    pub fn get_balances(&self) -> Vec<(String, Amount)> {
        let mut balances: Vec<(String, Amount)> = self
            .state
            .balances
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        balances.sort_by(|a, b| a.0.cmp(&b.0));
        balances
    }

    pub fn get_transaction(&self, id: &str) -> Option<Transaction> {
        let (block_index, transaction_index) = self.transaction_index.get(id)?;
        self.blocks
            .get(*block_index)?
            .transactions
            .get(*transaction_index)
            .cloned()
    }

    /// Replays the whole chain: hashes, links, seals, signatures, nonces and
    /// balances all have to hold.
    pub fn validate(&self) -> Result<(), ChainError> {
        self.replay(&self.blocks).map(|_| ())
    }

    pub fn validate_chain(&self) -> bool {
        self.validate().is_ok()
    }

    /// Salva la blockchain in formato JSON, scrivendo prima un file temporaneo
    /// così un'interruzione non lascia una catena troncata su disco.
    pub fn save_to_file<P: AsRef<Path>>(&self, path: P) -> std::io::Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let data = serde_json::to_string_pretty(&ChainFile {
            version: CHAIN_FILE_VERSION,
            blocks: self.blocks(),
        })
        .map_err(io::Error::other)?;

        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".tmp");
        let temporary = Path::new(&temporary);
        fs::write(temporary, data)?;
        fs::rename(temporary, path)
    }

    /// Rebuilds the chain from its blocks and the locally trusted genesis.
    pub fn load_from_file(path: impl AsRef<Path>, genesis: GenesisConfig) -> io::Result<Self> {
        #[derive(Deserialize)]
        struct Header {
            version: Option<u32>,
        }

        let data = fs::read_to_string(path)?;
        let invalid = |error| io::Error::new(io::ErrorKind::InvalidData, error);
        let header: Header = serde_json::from_str(&data).map_err(invalid)?;
        if header.version != Some(CHAIN_FILE_VERSION) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported chain JSON version; use a new CHAIN_PATH",
            ));
        }
        let file: ChainFile<Vec<Block>> = serde_json::from_str(&data).map_err(invalid)?;
        let mut chain = Self::new(genesis);
        chain.state = chain
            .replay(&file.blocks)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        chain.blocks = file.blocks;
        chain.rebuild_transaction_index();
        Ok(chain)
    }

    fn last_hash(&self) -> String {
        self.blocks
            .last()
            .expect("chain always has genesis")
            .hash
            .clone()
    }

    fn commit_block(&mut self, block: Block, state: LedgerState) {
        let block_index = self.blocks.len();
        self.blocks.push(block);
        for (transaction_index, transaction) in
            self.blocks[block_index].transactions.iter().enumerate()
        {
            self.transaction_index
                .insert(transaction.id.clone(), (block_index, transaction_index));
        }
        self.state = state;
        self.reconcile_mempool();
    }

    /// A remote block can confirm pending transactions or consume their
    /// nonce/funds with a different transaction. Revalidate the remaining
    /// sequence against the committed state before the next seal.
    fn reconcile_mempool(&mut self) {
        // drain sorts by sender and nonce, so a confirmed predecessor can be
        // removed while its still-valid successors remain queued. If one
        // transaction no longer fits, later nonces with a gap are dropped too.
        let pending = self.mempool.drain();
        for transaction in pending {
            let _ = self.queue_transaction(transaction);
        }
    }

    fn replay(&self, blocks: &[Block]) -> Result<LedgerState, ChainError> {
        let root = self.genesis.block();
        if blocks.first() != Some(&root) {
            return Err(ChainError::GenesisMismatch);
        }
        let mut state = LedgerState::from_genesis(&self.genesis);
        let mut seen = HashSet::new();
        for (index, pair) in blocks.windows(2).enumerate() {
            verify_block(
                &self.genesis,
                &pair[1],
                (index + 1) as u32,
                &pair[0].hash,
                &mut state,
                &mut seen,
            )?;
        }
        Ok(state)
    }

    fn rebuild_transaction_index(&mut self) {
        self.transaction_index.clear();
        for (block_index, block) in self.blocks.iter().enumerate().skip(1) {
            for (transaction_index, transaction) in block.transactions.iter().enumerate() {
                self.transaction_index
                    .insert(transaction.id.clone(), (block_index, transaction_index));
            }
        }
    }
}

/// Verifies one block against the state accumulated so far and applies it.
/// `state` and `seen` are only mutated on success paths, and callers work on a
/// copy, so a rejected block leaves the ledger untouched.
fn verify_block(
    genesis: &GenesisConfig,
    block: &Block,
    expected_index: u32,
    previous_hash: &str,
    state: &mut LedgerState,
    seen: &mut HashSet<String>,
) -> Result<(), ChainError> {
    if block.index != expected_index {
        return Err(ChainError::WrongIndex {
            expected: expected_index,
            found: block.index,
        });
    }
    if block.previous_hash != previous_hash {
        return Err(ChainError::BrokenLink(block.index));
    }
    if !block.is_hash_valid() {
        return Err(ChainError::CorruptedHash(block.index));
    }

    let key = genesis
        .authorities()
        .get(&block.authority)
        .ok_or_else(|| ChainError::UnauthorizedAuthority(block.authority.clone()))?;
    if block.authority_signature.is_none() {
        return Err(ChainError::UnsealedBlock(block.index));
    }
    if !block.verify_seal(key) {
        return Err(ChainError::InvalidSeal(block.index));
    }

    let mut registrations = HashMap::new();
    for transaction in &block.transactions {
        check_transaction_content(transaction)?;
        if !seen.insert(transaction.id.clone()) {
            return Err(ChainError::DuplicateTransaction(transaction.id.clone()));
        }
        if transaction.is_registration() {
            let key = state.registration_key(genesis, transaction)?;
            if registrations
                .insert(transaction.sender.clone(), key)
                .is_some()
            {
                return Err(ChainError::AccountAlreadyRegistered(
                    transaction.sender.clone(),
                ));
            }
        } else {
            apply_transaction(state, transaction)?;
        }
    }
    for (name, key) in registrations {
        state.insert_account(name, key, 0);
    }
    Ok(())
}

pub(crate) fn check_transaction_content(transaction: &Transaction) -> Result<(), ChainError> {
    if !transaction.has_valid_id() {
        return Err(ChainError::TamperedTransaction(transaction.id.clone()));
    }
    if !transaction.payload_within_limit() {
        return Err(ChainError::PayloadTooLarge {
            id: transaction.id.clone(),
            size: transaction.payload.as_ref().map_or(0, |data| data.len()),
            max: MAX_PAYLOAD_BYTES,
        });
    }

    Ok(())
}

fn apply_transaction(state: &mut LedgerState, transaction: &Transaction) -> Result<(), ChainError> {
    state.check_receiver(&transaction.receiver)?;
    if transaction.sender != MINT_ACCOUNT {
        state.check_signature(transaction)?;

        let expected = state.nonces.get(&transaction.sender).copied().unwrap_or(0);
        if transaction.nonce != expected {
            return Err(ChainError::InvalidNonce {
                sender: transaction.sender.clone(),
                expected,
                found: transaction.nonce,
            });
        }

        let balance = state
            .balances
            .get(&transaction.sender)
            .copied()
            .unwrap_or(0);
        if balance < transaction.amount {
            return Err(ChainError::InsufficientFunds {
                sender: transaction.sender.clone(),
                balance,
                amount: transaction.amount,
            });
        }

        state
            .balances
            .insert(transaction.sender.clone(), balance - transaction.amount);
        state.nonces.insert(
            transaction.sender.clone(),
            expected
                .checked_add(1)
                .ok_or_else(|| ChainError::NonceOverflow(transaction.sender.clone()))?,
        );
    }

    let credited = state
        .balances
        .get(&transaction.receiver)
        .copied()
        .expect("registered recipient has a balance")
        .checked_add(transaction.amount)
        .ok_or_else(|| ChainError::BalanceOverflow(transaction.receiver.clone()))?;
    state
        .balances
        .insert(transaction.receiver.clone(), credited);

    Ok(())
}
