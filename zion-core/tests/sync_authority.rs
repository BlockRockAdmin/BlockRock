use blockrock_core::block::Block;
use blockrock_core::blockchain::{Blockchain, ChainError, GenesisConfig};
use blockrock_core::transaction::Transaction;
use ed25519_dalek::SigningKey;
use serde_json::json;
use zion_core::network::sync::{
    apply_announcement, apply_snapshot, snapshot_of, BlockAnnouncement, BlockOutcome, ChainSnapshot,
};

fn honest_chain() -> (Blockchain, SigningKey) {
    let alice = SigningKey::from_bytes(&[1; 32]);
    let chain =
        Blockchain::new(GenesisConfig::single("alice".into(), alice.verifying_key()).unwrap());
    (chain, alice)
}

#[test]
fn an_untrusted_peer_cannot_supply_an_authority_for_its_blocks() {
    let (mut chain, _) = honest_chain();
    let mallory = SigningKey::from_bytes(&[2; 32]);
    let mut blocks = chain.get_blocks();
    let block = Block::sealed(
        1,
        vec![],
        blocks[0].hash.clone(),
        "mallory".into(),
        &mallory,
    );
    blocks.push(block.clone());
    let expected = ChainError::UnauthorizedAuthority("mallory".into());
    assert_eq!(
        apply_announcement(&mut chain, BlockAnnouncement { block }),
        Err(expected.clone())
    );
    assert_eq!(
        apply_snapshot(
            &mut chain,
            ChainSnapshot {
                blocks: blocks.clone()
            }
        ),
        Err(expected)
    );
    let legacy = json!({
        "blocks": blocks,
        "accounts": {"mallory": mallory.verifying_key()},
        "authorities": ["mallory"],
    });
    assert!(serde_json::from_value::<ChainSnapshot>(legacy).is_err());
    assert_eq!(chain.blocks().len(), 1);
    assert_eq!(chain.public_key("mallory"), None);
    assert_eq!(chain.authority_key("mallory"), None);
}

#[test]
fn a_block_announcement_cannot_attach_account_keys() {
    let (mut chain, alice) = honest_chain();
    let intruder = SigningKey::from_bytes(&[2; 32]);
    let block = Block::sealed(
        1,
        vec![],
        chain.blocks()[0].hash.clone(),
        "alice".into(),
        &alice,
    );
    let injected = json!({"block": block, "accounts": {"termometro": intruder.verifying_key()}});
    assert!(serde_json::from_value::<BlockAnnouncement>(injected).is_err());

    let forged = Transaction::new("termometro".into(), "termometro".into(), 0, 0, &intruder);
    let block = Block::sealed(
        1,
        vec![forged],
        chain.blocks()[0].hash.clone(),
        "alice".into(),
        &alice,
    );
    assert!(apply_announcement(&mut chain, BlockAnnouncement { block }).is_err());
    assert_eq!(chain.public_key("termometro"), None);
}

#[test]
fn a_sealed_registration_is_applied_by_both_live_sync_and_snapshot_replay() {
    let (mut chain, alice) = honest_chain();
    let sensor = SigningKey::from_bytes(&[3; 32]);
    let mut author = chain.clone();
    let mut follower = chain.clone();
    let registration = Transaction::registration("termometro".into(), &sensor);

    author
        .add_block(vec![registration], "alice", &alice)
        .unwrap();
    let reading = Transaction::new_with_payload(
        "termometro".into(),
        "termometro".into(),
        0,
        0,
        Some("22.5".into()),
        &sensor,
    );
    author.add_block(vec![reading], "alice", &alice).unwrap();

    for block in &author.blocks()[1..] {
        assert_eq!(
            apply_announcement(
                &mut chain,
                BlockAnnouncement {
                    block: block.clone()
                }
            ),
            Ok(BlockOutcome::Appended)
        );
    }
    assert!(apply_snapshot(&mut follower, snapshot_of(&author)).unwrap());
    assert_eq!(chain.blocks(), follower.blocks());
    for node in [chain, follower] {
        assert_eq!(node.public_key("termometro"), Some(&sensor.verifying_key()));
        assert_eq!(node.next_nonce("termometro"), 1);
    }
}
