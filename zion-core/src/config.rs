use crate::registration::RegistrationPolicy;
use blockrock_core::{genesis::GenesisConfig, transaction::Amount};
use dotenvy::dotenv;
use ed25519_dalek::VerifyingKey;
use std::collections::HashMap;
use std::env;
use std::path::PathBuf;

const DEFAULT_AUTHORITY_NAME: &str = "blockrock";
const DEFAULT_CHAIN_PATH: &str = "data/chain.json";
const DEFAULT_AUTHORITY_KEY_PATH: &str = "data/authority.key";
const DEFAULT_GRPC_PORT: u16 = 50051;

pub struct Config {
    pub trongrid_api_key: String,
    pub tron_address: String,
    /// Where the chain is persisted between restarts.
    pub chain_path: PathBuf,
    pub authority_name: String,
    /// Raw ed25519 seed this node seals blocks with, generated on first run.
    pub authority_key_path: PathBuf,
    pub genesis_authority: String,
    /// Full authority set. When omitted, the local identity is the sole authority.
    initial_authorities: HashMap<String, VerifyingKey>,
    genesis_accounts: HashMap<String, (VerifyingKey, Amount)>,
    pub registration_policy: RegistrationPolicy,
    /// Endpoint HTTP a cui spedire le decisioni metaboliche. Assente = il
    /// monitoraggio si limita a pubblicarle su `/metabolism`.
    pub metabolic_webhook: Option<String>,
    /// Porta del server gRPC. Configurabile perche' altrimenti due nodi sulla
    /// stessa macchina non possono convivere.
    pub grpc_port: u16,
}

impl Config {
    pub fn load() -> Result<Self, String> {
        dotenv().ok();
        let trongrid_api_key = env::var("TRONGRIDAPIKEY")
            .map_err(|e| format!("TRONGRIDAPIKEY environment variable not set: {}", e))?;
        let tron_address = env::var("TRON_ADDRESS")
            .map_err(|e| format!("TRON_ADDRESS environment variable not set: {}", e))?;
        let authority_name = env::var("AUTHORITY_NAME")
            .unwrap_or_else(|_| DEFAULT_AUTHORITY_NAME.to_string());
        let initial_authorities = parse_entries("INITIAL_AUTHORITIES", |entry| {
            let (name, hex) = entry.split_once(':').ok_or("expected name:pubkey_hex")?;
            Ok((name, parse_key(hex)?))
        })?;
        let genesis_accounts = parse_entries("GENESIS_ACCOUNTS", |entry| {
            let (name, fields) = entry.split_once(':').ok_or("expected name:pubkey_hex:amount")?;
            let (hex, amount) = fields.split_once(':').ok_or("expected name:pubkey_hex:amount")?;
            let amount = amount.trim().parse().map_err(|_| "amount must be a u64")?;
            Ok((name, (parse_key(hex)?, amount)))
        })?;
        let genesis_authority = env::var("GENESIS_AUTHORITY").unwrap_or_else(|_| {
            if initial_authorities.is_empty() {
                authority_name.clone()
            } else {
                DEFAULT_AUTHORITY_NAME.to_string()
            }
        });
        let registration_policy = RegistrationPolicy::from_config(
            &env::var("REGISTRATION_POLICY").unwrap_or_else(|_| "admin".into()),
            env::var("ADMIN_TOKEN").ok().as_deref(),
        )?;
        Ok(Config {
            trongrid_api_key,
            tron_address,
            chain_path: path_or_default("CHAIN_PATH", DEFAULT_CHAIN_PATH),
            authority_name,
            genesis_authority,
            genesis_accounts,
            registration_policy,
            authority_key_path: path_or_default("AUTHORITY_KEY_PATH", DEFAULT_AUTHORITY_KEY_PATH),
            initial_authorities,
            grpc_port: match env::var("GRPC_PORT") {
                Ok(raw) => raw
                    .trim()
                    .parse()
                    .map_err(|e| format!("GRPC_PORT is not a valid port: {}", e))?,
                Err(_) => DEFAULT_GRPC_PORT,
            },
            metabolic_webhook: env::var("METABOLIC_WEBHOOK")
                .ok()
                .map(|url| url.trim().to_string())
                .filter(|url| !url.is_empty()),
        })
    }

    pub fn genesis(&self, local_key: VerifyingKey) -> Result<GenesisConfig, String> {
        let mut authorities = self.initial_authorities.clone();
        if authorities.is_empty() {
            authorities.insert(self.authority_name.clone(), local_key);
        } else if authorities.get(&self.authority_name).is_some_and(|key| key != &local_key) {
            return Err(format!("local seed does not match INITIAL_AUTHORITIES for '{}'", self.authority_name));
        }
        GenesisConfig::new(self.genesis_authority.clone(), authorities, self.genesis_accounts.clone())
            .map_err(|error| error.to_string())
    }
}

fn path_or_default(variable: &str, default: &str) -> PathBuf {
    env::var(variable)
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(default))
}

fn parse_entries<T>(
    variable: &str,
    parse: impl Fn(&str) -> Result<(&str, T), &'static str>,
) -> Result<HashMap<String, T>, String> {
    let raw = match env::var(variable) {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => return Ok(HashMap::new()),
        Err(error) => return Err(format!("{variable}: {error}")),
    };
    let mut entries = HashMap::new();
    if raw.trim().is_empty() {
        return Ok(entries);
    }
    for entry in raw.split(',') {
        let (name, value) = parse(entry.trim()).map_err(|error| format!("{variable}: {error}"))?;
        if entries.insert(name.to_owned(), value).is_some() {
            return Err(format!("{variable}: duplicate name '{name}'"));
        }
    }
    Ok(entries)
}

fn parse_key(hex: &str) -> Result<VerifyingKey, &'static str> {
    let mut bytes = [0; 32];
    hex::decode_to_slice(hex.trim(), &mut bytes).map_err(|_| "key must be 32 bytes in hex")?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| "invalid Ed25519 public key")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    #[test]
    fn local_identity_cannot_replace_the_configured_validator_key() {
        let mut config = Config {
            trongrid_api_key: String::new(),
            tron_address: String::new(),
            chain_path: PathBuf::new(),
            authority_name: "blockrock".into(),
            authority_key_path: PathBuf::new(),
            genesis_authority: "blockrock".into(),
            initial_authorities: HashMap::new(),
            genesis_accounts: HashMap::new(),
            registration_policy: RegistrationPolicy::default(),
            metabolic_webhook: None,
            grpc_port: 0,
        };
        let trusted = SigningKey::from_bytes(&[1; 32]).verifying_key();
        let other = SigningKey::from_bytes(&[2; 32]).verifying_key();
        let single = config.genesis(trusted).unwrap();
        assert_eq!(single.authorities().get("blockrock"), Some(&trusted));
        config.initial_authorities.insert("blockrock".into(), trusted);
        assert!(config.genesis(other).unwrap_err().contains("local seed does not match"));
        config.authority_name = "follower".into();
        let follower = config.genesis(other).unwrap();
        assert_eq!(follower.digest(), single.digest());
        assert_eq!(follower.authorities().get("follower"), None);
    }
}
