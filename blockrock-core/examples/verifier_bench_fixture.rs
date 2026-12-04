//! Generates a fixed benchmark of 100 signed blocks plus genesis.

#[path = "support/replay_profile.rs"]
mod replay_profile;

use std::env;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use blockrock_core::{audit, block::Block, blockchain::Blockchain, transaction::Transaction};
use ed25519_dalek::SigningKey;
use serde_json::json;

const AUTHORITY: &str = "validator-a";
const SIGNED_BLOCKS: u32 = 100;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let [output] = arguments.as_slice() else {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "uso: verifier_bench_fixture DIRECTORY_OUTPUT",
        )
        .into());
    };
    let output = Path::new(output);
    let validator = SigningKey::from_bytes(&[1; 32]);
    let alice = SigningKey::from_bytes(&[3; 32]);
    let bob = SigningKey::from_bytes(&[4; 32]);
    let mut config = json!({
        "authority": AUTHORITY,
        "authorities": [{
            "name": AUTHORITY,
            "public_key": hex::encode(validator.verifying_key().as_bytes())
        }],
        "accounts": [
            {"name": "Alice", "public_key": hex::encode(alice.verifying_key().as_bytes()), "amount": 100},
            {"name": "Bob", "public_key": hex::encode(bob.verifying_key().as_bytes()), "amount": 50}
        ]
    });
    let (_, genesis) = replay_profile::convert(&serde_json::to_vec(&config)?)?;
    let mut chain = Blockchain::new(genesis);

    let genesis = chain.blocks()[0].hash.clone();
    let mut previous_hash = genesis.clone();
    for index in 1..=SIGNED_BLOCKS {
        let payment = Transaction::new(
            "Alice".into(),
            "Bob".into(),
            1,
            u64::from(index - 1),
            &alice,
        );
        let mut block = Block::with_timestamp(
            index,
            vec![payment],
            previous_hash,
            AUTHORITY.into(),
            1_700_000_000 + u64::from(index),
        );
        block.seal(&validator);
        previous_hash = block.hash.clone();
        chain.try_append_block(block)?;
    }
    chain.validate()?;
    config["tip"] = json!({ "height": SIGNED_BLOCKS, "hash": previous_hash });
    let profile = json!({
        "genesis_hash": genesis,
        "authorities": config["authorities"],
        "tip": config["tip"]
    });
    let profile = audit::TrustedProfile::from_json(&serde_json::to_vec(&profile)?)?;
    let brau = audit::export(chain.blocks(), &profile)?;
    let (brpf, _) = replay_profile::convert(&serde_json::to_vec(&config)?)?;
    fs::create_dir_all(output)?;
    fs::write(output.join("bench.brau"), brau)?;
    fs::write(output.join("bench.brpf"), brpf)?;
    Ok(())
}
