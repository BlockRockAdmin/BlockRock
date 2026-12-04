use std::collections::BTreeMap;
use std::io;

use blockrock_core::audit::{MAX_BLOCKS, MAX_EXPORT_BYTES};
use blockrock_core::blockchain::GenesisConfig;
use ed25519_dalek::VerifyingKey;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileJson {
    authority: String,
    authorities: Vec<Authority>,
    accounts: Vec<Account>,
    tip: Option<Tip>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Authority {
    name: String,
    public_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
    name: String,
    public_key: String,
    amount: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tip {
    height: u32,
    hash: String,
}

pub fn convert(json: &[u8]) -> io::Result<(Vec<u8>, GenesisConfig)> {
    let profile: ProfileJson = serde_json::from_slice(json).map_err(invalid)?;
    let mut authorities = BTreeMap::new();
    for entry in profile.authorities {
        if authorities
            .insert(entry.name, key(&entry.public_key)?)
            .is_some()
        {
            return Err(invalid("duplicate authority name"));
        }
    }
    let mut accounts = BTreeMap::new();
    for entry in profile.accounts {
        if accounts
            .insert(entry.name, (key(&entry.public_key)?, entry.amount))
            .is_some()
        {
            return Err(invalid("duplicate account name"));
        }
    }
    let genesis = GenesisConfig::new(
        profile.authority.clone(),
        authorities.clone().into_iter().collect(),
        accounts.clone().into_iter().collect(),
    )
    .map_err(invalid)?;

    let mut bytes = b"BRPF\x02\x00".to_vec();
    put_name(&mut bytes, &profile.authority);
    put_count(&mut bytes, authorities.len())?;
    for (name, key) in authorities {
        put_name(&mut bytes, &name);
        bytes.extend_from_slice(key.as_bytes());
    }
    put_count(&mut bytes, accounts.len())?;
    for (name, (key, amount)) in accounts {
        put_name(&mut bytes, &name);
        bytes.extend_from_slice(key.as_bytes());
        bytes.extend_from_slice(&amount.to_le_bytes());
    }
    if let Some(tip) = profile.tip {
        if tip.height >= MAX_BLOCKS {
            return Err(invalid("tip height exceeds BRAU v1 range"));
        }
        bytes.push(1);
        bytes.extend_from_slice(&tip.height.to_le_bytes());
        bytes.extend_from_slice(&hex32(&tip.hash)?);
    } else {
        bytes.push(0);
    }
    if bytes.len() > MAX_EXPORT_BYTES {
        return Err(invalid("BRPF v2 exceeds 16 MiB"));
    }
    Ok((bytes, genesis))
}

fn put_count(bytes: &mut Vec<u8>, count: usize) -> io::Result<()> {
    bytes.extend_from_slice(&u32::try_from(count).map_err(invalid)?.to_le_bytes());
    Ok(())
}

fn put_name(bytes: &mut Vec<u8>, name: &str) {
    // GenesisConfig has already bounded the name to 128 bytes.
    bytes.extend_from_slice(&(name.len() as u32).to_le_bytes());
    bytes.extend_from_slice(name.as_bytes());
}

fn key(hex: &str) -> io::Result<VerifyingKey> {
    VerifyingKey::from_bytes(&hex32(hex)?).map_err(invalid)
}

fn hex32(value: &str) -> io::Result<[u8; 32]> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(invalid("expected 64 lowercase hexadecimal characters"));
    }
    let mut bytes = [0; 32];
    hex::decode_to_slice(value, &mut bytes).map_err(invalid)?;
    Ok(bytes)
}

fn invalid(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
