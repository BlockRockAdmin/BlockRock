use blockrock_core::blockchain::{Blockchain, GenesisConfig};
use blockrock_core::transaction::Transaction;
use ed25519_dalek::SigningKey;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use tempfile::tempdir;

#[test]
fn save_and_load_chain_ignores_forged_cache_fields() {
    let authority = SigningKey::from_bytes(&[1; 32]);
    let alice = SigningKey::from_bytes(&[2; 32]);
    let bob = SigningKey::from_bytes(&[3; 32]);
    let config = GenesisConfig::new(
        "Node1".into(),
        HashMap::from([("Node1".into(), authority.verifying_key())]),
        HashMap::from([("Alice".into(), (alice.verifying_key(), 100))]),
    )
    .unwrap();
    let mut chain = Blockchain::new(config.clone());
    let registration = Transaction::registration("Bob".into(), &bob);
    let tx = Transaction::new("Alice".into(), "Bob".into(), 5, 0, &alice);
    chain
        .add_block(vec![registration.clone()], "Node1", &authority)
        .unwrap();
    chain
        .add_block(vec![tx.clone()], "Node1", &authority)
        .unwrap();

    let dir = tempdir().unwrap();
    let path = dir.path().join("nested").join("chain.json");
    chain.save_to_file(&path).unwrap();
    let mut file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    file["balances"] = json!({"Alice": 1, "Mallory": 500});
    file["nonces"] = json!({"Alice": 999});
    file["public_keys"] = json!({"Bob": alice.verifying_key(), "Mallory": alice.verifying_key()});
    file["authorities"] = json!(["Mallory"]);
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();

    let loaded = Blockchain::load_from_file(&path, config).unwrap();
    assert_eq!(loaded.blocks(), chain.blocks());
    assert_eq!(loaded.get_balances(), chain.get_balances());
    assert_eq!(loaded.next_nonce("Alice"), 1);
    assert_eq!(loaded.next_nonce("Bob"), 0);
    assert_eq!(loaded.public_key("Bob"), Some(&bob.verifying_key()));
    assert_eq!(loaded.public_key("Mallory"), None);
    assert_eq!(loaded.authority_key("Mallory"), None);
    assert_eq!(loaded.get_transaction(&tx.id), Some(tx));
    assert_eq!(loaded.get_transaction(&registration.id), Some(registration));
}

#[test]
fn legacy_and_mismatched_archives_are_rejected_without_rewriting() {
    let key = SigningKey::from_bytes(&[1; 32]).verifying_key();
    let config = GenesisConfig::single("local".into(), key).unwrap();
    let dir = tempdir().unwrap();
    let path = dir.path().join("chain.json");
    fs::write(&path, br#"{"blocks":[],"balances":{"Alice":100}}"#).unwrap();
    assert!(Blockchain::load_from_file(&path, config.clone())
        .unwrap_err()
        .to_string()
        .contains("new CHAIN_PATH"));

    Blockchain::new(config).save_to_file(&path).unwrap();
    let different = GenesisConfig::single("other".into(), key).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(Blockchain::load_from_file(&path, different)
        .unwrap_err()
        .to_string()
        .contains("genesis"));
    assert_eq!(fs::read(path).unwrap(), bytes);
}
