use std::fs;
use std::path::Path;

use blockrock_verifier::{verify, TrustedProfile};
use serde_json::Value;

fn decode_hex(value: &Value) -> [u8; 32] {
    let value = value.as_str().unwrap();
    assert_eq!(value.len(), 64);
    core::array::from_fn(|i| u8::from_str_radix(&value[2 * i..2 * i + 2], 16).unwrap())
}

fn fixture_profile(json: &Value) -> Vec<u8> {
    let mut bytes = b"BRPF\x01\x00".to_vec();
    bytes.extend_from_slice(&decode_hex(&json["genesis_hash"]));
    let mut authorities = json["authorities"].as_array().unwrap().clone();
    authorities.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    bytes.extend_from_slice(&(authorities.len() as u32).to_le_bytes());
    for entry in authorities {
        let name = entry["name"].as_str().unwrap();
        bytes.extend_from_slice(&(name.len() as u32).to_le_bytes());
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(&decode_hex(&entry["public_key"]));
    }
    let tip = &json["tip"];
    bytes.push(u8::from(!tip.is_null()));
    if !tip.is_null() {
        let height = u32::try_from(tip["height"].as_u64().unwrap()).unwrap();
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&decode_hex(&tip["hash"]));
    }
    bytes
}

#[test]
fn brau_matches_manifest() {
    let directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../blockrock-core/tests/fixtures/audit");
    let manifest: Vec<Value> =
        serde_json::from_slice(&fs::read(directory.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest.len(), 39);

    for case in manifest {
        let name = case["name"].as_str().unwrap();
        let file = |key: &str| fs::read(directory.join(case[key].as_str().unwrap())).unwrap();
        let mut export = file("brau");
        if let Some(size) = case["pad_to_bytes"].as_u64() {
            let size = usize::try_from(size).unwrap();
            assert!(size >= export.len(), "{name}");
            export.resize(size, 0);
        }
        let json = serde_json::from_slice(&file("profile")).unwrap();
        let brpf = fixture_profile(&json);
        let profile = TrustedProfile::from_brpf(&brpf).unwrap();
        let result = verify(&export, &profile);
        let expected_index: Option<u32> =
            serde_json::from_value(case["block_index"].clone()).unwrap();

        assert_eq!(
            result.outcome.as_str(),
            case["outcome"].as_str().unwrap(),
            "{name}"
        );
        assert_eq!(result.block_index, expected_index, "{name}");
        if let Some(index) = result.block_index {
            assert_eq!(result.blocks, index, "{name}");
        }
        println!(
            "{name} {} {} blocks={}",
            result.outcome.as_str(),
            result
                .block_index
                .map_or("-".to_owned(), |index| index.to_string()),
            result.blocks
        );
    }
    println!("Parità host BRAU 39/39");
}

#[test]
fn rejects_invalid_brpf() {
    let key = ed25519_dalek::SigningKey::from_bytes(&[1; 32]).verifying_key();
    let profile = serde_json::json!({
        "genesis_hash": "0".repeat(64),
        "authorities": [
            { "name": "a", "public_key": key.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>() },
            { "name": "b", "public_key": key.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>() }
        ],
        "tip": { "height": 9_999, "hash": "0".repeat(64) }
    });
    let good = fixture_profile(&profile);
    assert!(TrustedProfile::from_brpf(&good).is_ok());
    for end in 0..good.len() {
        assert!(TrustedProfile::from_brpf(&good[..end]).is_err(), "{end}");
    }
    let mut bad = good.clone();
    bad.push(0);
    assert!(TrustedProfile::from_brpf(&bad).is_err());
    // Each entry has a four-byte name length, a one-byte name and a 32-byte key.
    let first_name = 42 + 4;
    let second_name = first_name + 37;
    let tip = second_name + 1 + 32;
    for (offset, value) in [(4, 2), (first_name, b'z'), (second_name, b'a'), (tip, 2)] {
        let mut bad = good.clone();
        bad[offset] = value;
        assert!(TrustedProfile::from_brpf(&bad).is_err(), "{offset}");
    }
    let mut bad = good;
    bad[tip + 1..tip + 5].copy_from_slice(&10_000u32.to_le_bytes());
    assert!(TrustedProfile::from_brpf(&bad).is_err());
}
