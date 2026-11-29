//! Host export and verification for the BRAU v1 audit format.

mod wire;

use std::collections::BTreeMap;
use std::{fmt, io};

use ed25519_dalek::VerifyingKey;
use serde::Deserialize;

use crate::block::Block;
use crate::transaction::Transaction;

use self::wire::{Reader, Writer};

pub const MAX_EXPORT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_BLOCKS: u32 = 10_000;
const MAGIC: &[u8; 4] = b"BRAU";
const VERSION: u16 = 1;

/// The profile is supplied separately by the caller, outside the export's trust boundary.
pub struct TrustedProfile {
    genesis_hash: String,
    authorities: BTreeMap<String, VerifyingKey>,
    tip: Option<Tip>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileJson {
    genesis_hash: String,
    authorities: Vec<AuthorityJson>,
    tip: Option<Tip>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthorityJson {
    name: String,
    public_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tip {
    height: u32,
    hash: String,
}

impl TrustedProfile {
    pub fn from_json(bytes: &[u8]) -> io::Result<Self> {
        let profile: ProfileJson = serde_json::from_slice(bytes).map_err(invalid_profile)?;
        decode_hex(&profile.genesis_hash)?;
        if let Some(tip) = &profile.tip {
            decode_hex(&tip.hash)?;
            if tip.height >= MAX_BLOCKS {
                return Err(invalid_profile("tip height exceeds BRAU v1 range"));
            }
        }

        let mut authorities = BTreeMap::new();
        for authority in profile.authorities {
            let bytes = decode_hex(&authority.public_key)?;
            let key = VerifyingKey::from_bytes(&bytes).map_err(invalid_profile)?;
            if authorities.insert(authority.name, key).is_some() {
                return Err(invalid_profile("duplicate authority name"));
            }
        }
        Ok(Self {
            genesis_hash: profile.genesis_hash,
            authorities,
            tip: profile.tip,
        })
    }

    /// Encodes the validated profile for the bare-metal verifier.
    pub fn to_brpf(&self) -> io::Result<Vec<u8>> {
        let mut bytes = b"BRPF\x01\x00".to_vec();
        bytes.extend_from_slice(&decode_hex(&self.genesis_hash)?);
        let count = u32::try_from(self.authorities.len()).map_err(invalid_profile)?;
        bytes.extend_from_slice(&count.to_le_bytes());
        for (name, key) in &self.authorities {
            if name.len() > MAX_EXPORT_BYTES {
                return Err(invalid_profile(
                    "authority name exceeds BRPF v1 length limit",
                ));
            }
            bytes.extend_from_slice(&(name.len() as u32).to_le_bytes());
            bytes.extend_from_slice(name.as_bytes());
            bytes.extend_from_slice(key.as_bytes());
        }
        if let Some(tip) = &self.tip {
            bytes.push(1);
            bytes.extend_from_slice(&tip.height.to_le_bytes());
            bytes.extend_from_slice(&decode_hex(&tip.hash)?);
        } else {
            bytes.push(0);
        }
        Ok(bytes)
    }
}

fn decode_hex(value: &str) -> io::Result<[u8; 32]> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(invalid_profile(
            "expected 64 lowercase hexadecimal characters",
        ));
    }
    let mut bytes = [0; 32];
    hex::decode_to_slice(value, &mut bytes).map_err(invalid_profile)?;
    Ok(bytes)
}

fn invalid_profile(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

macro_rules! error_codes {
    ($($variant:ident => $code:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum ErrorCode { $($variant),+ }

        impl ErrorCode {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $code),+ }
            }
        }
    };
}

error_codes! {
    ExportLimit => "export_limit",
    EmptyInput => "empty_input",
    Magic => "magic",
    Version => "version",
    EmptyChain => "empty_chain",
    BlockLimit => "block_limit",
    LengthLimit => "length_limit",
    Truncated => "truncated",
    Utf8 => "utf8",
    OptionTag => "option_tag",
    RecordTrailing => "record_trailing",
    TrailingBytes => "trailing_bytes",
    Index => "index",
    Link => "link",
    Hash => "hash",
    Genesis => "genesis",
    Authority => "authority",
    MissingSeal => "missing_seal",
    Seal => "seal",
    TransactionId => "transaction_id",
    TipHeight => "tip_height",
    TipHash => "tip_hash",
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuditError {
    pub code: ErrorCode,
    /// Zero-based record position. Header, file-wide and checkpoint errors have no position.
    pub block_index: Option<u32>,
}

impl ErrorCode {
    fn global(self) -> AuditError {
        AuditError {
            code: self,
            block_index: None,
        }
    }

    fn at(self, position: u32) -> AuditError {
        AuditError {
            code: self,
            block_index: Some(position),
        }
    }
}

impl fmt::Display for AuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code.as_str())?;
        if let Some(index) = self.block_index {
            write!(f, " (block {index})")?;
        }
        Ok(())
    }
}

impl std::error::Error for AuditError {}

/// Returns serialized blocks after checking them against the trusted profile.
pub fn export(blocks: &[Block], profile: &TrustedProfile) -> Result<Vec<u8>, AuditError> {
    let count = u32::try_from(blocks.len()).map_err(|_| ErrorCode::BlockLimit.global())?;
    check_count(count).map_err(ErrorCode::global)?;

    let mut writer = Writer::new();
    writer.header(count).map_err(ErrorCode::global)?;
    let mut previous_hash = "0";
    for (position, block) in (0..count).zip(blocks) {
        writer.block(block).map_err(ErrorCode::global)?;
        check_block(block, position, previous_hash, profile).map_err(|code| code.at(position))?;
        previous_hash = &block.hash;
    }
    check_tip(count, previous_hash, profile).map_err(ErrorCode::global)?;
    Ok(writer.finish())
}

/// Parses and audits records in order, returning the first failure under the v1 rules.
pub fn verify(bytes: &[u8], profile: &TrustedProfile) -> Result<(), AuditError> {
    if bytes.len() > MAX_EXPORT_BYTES {
        return Err(ErrorCode::ExportLimit.global());
    }
    if bytes.is_empty() {
        return Err(ErrorCode::EmptyInput.global());
    }
    let mut reader = Reader::new(bytes);
    let count = reader.header().map_err(ErrorCode::global)?;
    check_count(count).map_err(ErrorCode::global)?;

    let mut previous_hash = String::from("0");
    for position in 0..count {
        let block = reader.block().map_err(|code| code.at(position))?;
        check_block(&block, position, &previous_hash, profile).map_err(|code| code.at(position))?;
        previous_hash = block.hash;
    }
    reader
        .finish(ErrorCode::TrailingBytes)
        .map_err(ErrorCode::global)?;
    check_tip(count, &previous_hash, profile).map_err(ErrorCode::global)
}

fn check_count(count: u32) -> Result<(), ErrorCode> {
    match count {
        0 => Err(ErrorCode::EmptyChain),
        1..=MAX_BLOCKS => Ok(()),
        _ => Err(ErrorCode::BlockLimit),
    }
}

fn check_block(
    block: &Block,
    position: u32,
    previous_hash: &str,
    profile: &TrustedProfile,
) -> Result<(), ErrorCode> {
    if block.index != position {
        return Err(ErrorCode::Index);
    }
    if block.previous_hash != previous_hash {
        return Err(ErrorCode::Link);
    }
    if block.calculate_hash() != block.hash {
        return Err(ErrorCode::Hash);
    }

    if position == 0 {
        if block.hash != profile.genesis_hash {
            return Err(ErrorCode::Genesis);
        }
    } else {
        let key = profile
            .authorities
            .get(&block.authority)
            .ok_or(ErrorCode::Authority)?;
        if block.authority_signature.is_none() {
            return Err(ErrorCode::MissingSeal);
        }
        if !block.verify_seal(key) {
            return Err(ErrorCode::Seal);
        }
    }
    if !block.transactions.iter().all(Transaction::has_valid_id) {
        return Err(ErrorCode::TransactionId);
    }
    Ok(())
}

fn check_tip(count: u32, hash: &str, profile: &TrustedProfile) -> Result<(), ErrorCode> {
    if let Some(tip) = &profile.tip {
        if tip.height != count - 1 {
            return Err(ErrorCode::TipHeight);
        }
        if tip.hash != hash {
            return Err(ErrorCode::TipHash);
        }
    }
    Ok(())
}
