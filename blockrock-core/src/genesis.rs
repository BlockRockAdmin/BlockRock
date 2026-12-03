use crate::{
    block::Block,
    blockchain::ChainError,
    transaction::{Amount, Transaction},
};
use ed25519_dalek::VerifyingKey;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};

pub const MINT_ACCOUNT: &str = "System";
pub const REGISTRY_ACCOUNT: &str = "Registry";
pub const GENESIS_RECORD: &str = "Genesis";
pub const MAX_ACCOUNT_NAME_BYTES: usize = 128;

/// The fixed timestamp makes the genesis block reproducible from its committed configuration.
const GENESIS_TIMESTAMP: u64 = 0;
const GENESIS_DOMAIN: &[u8] = b"blockrock.genesis.v1";

#[derive(Debug, Clone)]
pub struct GenesisConfig {
    authority: String,
    authorities: BTreeMap<String, VerifyingKey>,
    accounts: BTreeMap<String, (VerifyingKey, Amount)>,
}

impl GenesisConfig {
    pub fn new(
        authority: String,
        authorities: HashMap<String, VerifyingKey>,
        accounts: HashMap<String, (VerifyingKey, Amount)>,
    ) -> Result<Self, ChainError> {
        if !authorities.contains_key(&authority) {
            return Err(ChainError::InvalidGenesis(format!(
                "genesis authority '{authority}' is missing from the PoA set"
            )));
        }
        for (name, key) in &authorities {
            validate_name_and_key(name, key)?;
        }
        for (name, (key, _)) in &accounts {
            validate_name_and_key(name, key)?;
            if authorities.contains_key(name) {
                return Err(ChainError::InvalidGenesis(format!(
                    "'{name}' is both an account and an authority"
                )));
            }
        }
        Ok(Self {
            authority,
            authorities: authorities.into_iter().collect(),
            accounts: accounts.into_iter().collect(),
        })
    }

    pub fn single(authority: String, key: VerifyingKey) -> Result<Self, ChainError> {
        Self::new(
            authority.clone(),
            HashMap::from([(authority, key)]),
            HashMap::new(),
        )
    }

    pub fn authorities(&self) -> &BTreeMap<String, VerifyingKey> {
        &self.authorities
    }

    pub(crate) fn accounts(&self) -> &BTreeMap<String, (VerifyingKey, Amount)> {
        &self.accounts
    }

    pub fn digest(&self) -> String {
        fn put_name(hash: &mut Sha256, name: &str) {
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name.as_bytes());
        }

        let mut hash = Sha256::new();
        hash.update(GENESIS_DOMAIN);
        put_name(&mut hash, &self.authority);
        hash.update((self.authorities.len() as u64).to_le_bytes());
        for (name, key) in &self.authorities {
            put_name(&mut hash, name);
            hash.update(key.as_bytes());
        }
        hash.update((self.accounts.len() as u64).to_le_bytes());
        for (name, (key, amount)) in &self.accounts {
            put_name(&mut hash, name);
            hash.update(key.as_bytes());
            hash.update(amount.to_le_bytes());
        }
        hex::encode(hash.finalize())
    }

    pub(crate) fn block(&self) -> Block {
        let metadata = Transaction::unsigned_with_payload(
            GENESIS_RECORD.into(),
            GENESIS_RECORD.into(),
            0,
            0,
            Some(self.digest()),
        );
        Block::with_timestamp(
            0,
            vec![metadata],
            "0".into(),
            self.authority.clone(),
            GENESIS_TIMESTAMP,
        )
    }
}

pub(crate) fn is_reserved_name(name: &str) -> bool {
    matches!(name, MINT_ACCOUNT | REGISTRY_ACCOUNT | GENESIS_RECORD)
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_ACCOUNT_NAME_BYTES
        && name.trim() == name
        && !name.chars().any(char::is_control)
        && !is_reserved_name(name)
}

fn validate_name_and_key(name: &str, key: &VerifyingKey) -> Result<(), ChainError> {
    if !valid_name(name) || key.is_weak() {
        return Err(ChainError::InvalidGenesis(format!(
            "invalid name or key for '{name}'"
        )));
    }
    Ok(())
}
