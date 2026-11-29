//! Generates a fixed benchmark of 100 signed blocks plus genesis.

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
    let mut chain = Blockchain::new_single(AUTHORITY.into());
    chain.register_authority(AUTHORITY, validator.verifying_key());
    chain.add_public_key("Alice", alice.verifying_key());

    let genesis = chain.blocks[0].hash.clone();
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
        chain.blocks.push(block);
    }
    chain.validate()?;
    let profile = json!({
        "genesis_hash": genesis,
        "authorities": [{
            "name": AUTHORITY,
            "public_key": hex::encode(validator.verifying_key().as_bytes())
        }],
        "tip": { "height": SIGNED_BLOCKS, "hash": previous_hash }
    });
    let profile = audit::TrustedProfile::from_json(&serde_json::to_vec(&profile)?)?;
    let brau = audit::export(&chain.blocks, &profile)?;
    let brpf = profile.to_brpf()?;
    fs::create_dir_all(output)?;
    fs::write(output.join("bench.brau"), brau)?;
    fs::write(output.join("bench.brpf"), brpf)?;
    Ok(())
}
