use blockrock_core::blockchain::{Blockchain, ChainError, GenesisConfig, MINT_ACCOUNT};
use blockrock_core::transaction::{Transaction, MAX_PAYLOAD_BYTES};
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use std::collections::HashMap;
use std::sync::Arc;
use tempfile::TempDir;
use tokio::sync::{mpsc, Mutex};
use zion_core::identity::NodeIdentity;
use zion_core::ledger;
use zion_core::network::transactions::{
    apply_transaction, TransactionAnnouncement, TransactionResponse,
};
use zion_core::registration::RegistrationPolicy;
use zion_core::storage::ChainStore;

fn fixture() -> (Blockchain, SigningKey, SigningKey) {
    let authority = SigningKey::generate(&mut OsRng);
    let sender = SigningKey::generate(&mut OsRng);
    let chain = Blockchain::new(
        GenesisConfig::new(
            "validator".into(),
            HashMap::from([("validator".into(), authority.verifying_key())]),
            HashMap::from([
                ("Alice".into(), (sender.verifying_key(), 100)),
                ("Bob".into(), (sender.verifying_key(), 50)),
            ]),
        )
        .unwrap(),
    );
    (chain, authority, sender)
}

fn packet(
    chain: &Blockchain,
    sender: &SigningKey,
    amount: u64,
    nonce: u64,
) -> TransactionAnnouncement {
    TransactionAnnouncement {
        genesis_hash: chain.genesis_hash().unwrap().to_owned(),
        transaction: Transaction::new("Alice".into(), "Bob".into(), amount, nonce, sender),
    }
}

#[test]
fn a_valid_packet_queues_without_changing_committed_state() {
    let (mut chain, _, sender) = fixture();
    let message = packet(&chain, &sender, 10, 0);
    assert_eq!(
        apply_transaction(&mut chain, message, &RegistrationPolicy::Open),
        Ok(TransactionResponse::Accepted)
    );
    assert_eq!(chain.pending_count(), 1);
    assert_eq!(chain.blocks().len(), 1);
    assert_eq!(chain.balance_of("Alice"), 100);
    assert_eq!(chain.next_nonce("Alice"), 0);
    assert_eq!(chain.public_key("Alice"), Some(&sender.verifying_key()));
}

#[test]
fn repeated_packets_are_known_before_and_after_the_block() {
    let (mut chain, authority, sender) = fixture();
    let message = packet(&chain, &sender, 10, 0);
    apply_transaction(&mut chain, message.clone(), &RegistrationPolicy::Open).unwrap();
    assert_eq!(
        apply_transaction(&mut chain, message.clone(), &RegistrationPolicy::Open),
        Ok(TransactionResponse::Known)
    );
    assert_eq!(chain.pending_count(), 1);
    chain.seal_mempool("validator", &authority).unwrap();
    assert_eq!(
        apply_transaction(&mut chain, message, &RegistrationPolicy::Open),
        Ok(TransactionResponse::Confirmed)
    );
    assert_eq!(chain.pending_count(), 0);
    assert_eq!(chain.balance_of("Alice"), 90);
}

#[test]
fn invalid_packets_do_not_learn_a_key_or_change_any_committed_state() {
    let (chain, _, sender) = fixture();
    let valid = packet(&chain, &sender, 10, 0);
    let mut variants = vec![
        packet(&chain, &sender, 101, 0),
        packet(&chain, &sender, 10, 1),
    ];
    let mut tampered = valid.clone();
    tampered.transaction.amount = 99;
    variants.push(tampered);
    let mut bad_signature = valid.clone();
    bad_signature.transaction.signature = None;
    variants.push(bad_signature);
    let mut foreign = valid.clone();
    foreign.genesis_hash = "another-network".into();
    variants.push(foreign);
    let mut oversized = valid.clone();
    oversized.transaction = Transaction::new_with_payload(
        "Alice".into(),
        "Bob".into(),
        0,
        0,
        Some("x".repeat(MAX_PAYLOAD_BYTES + 1)),
        &sender,
    );
    variants.push(oversized);
    let mut mint = valid;
    mint.transaction = Transaction::new(MINT_ACCOUNT.into(), "Bob".into(), 10, 0, &sender);
    variants.push(mint);
    for message in variants {
        let mut receiver = chain.clone();
        assert!(apply_transaction(&mut receiver, message, &RegistrationPolicy::Open).is_err());
        assert_eq!(receiver.public_key("Alice"), Some(&sender.verifying_key()));
        assert_eq!(receiver.get_balances(), chain.get_balances());
        assert_eq!(receiver.next_nonce("Alice"), 0);
        assert_eq!(receiver.blocks().len(), 1);
        assert_eq!(receiver.pending_count(), 0);
    }
}

#[test]
fn gossip_rejects_an_attached_key_and_a_spend_from_an_unregistered_sender() {
    let (mut chain, _, _) = fixture();
    let impostor = SigningKey::from_bytes(&[3; 32]);
    let mut message = packet(&chain, &impostor, 0, 0);
    message.transaction = Transaction::new("Mallory".into(), "Bob".into(), 0, 0, &impostor);
    let mut legacy = serde_json::to_value(&message).unwrap();
    legacy["sender_key"] = serde_json::json!(impostor.verifying_key());
    assert!(serde_json::from_value::<TransactionAnnouncement>(legacy).is_err());
    assert_eq!(
        apply_transaction(&mut chain, message, &RegistrationPolicy::Open),
        Err(ChainError::UnknownSender("Mallory".into()))
    );
    assert_eq!(chain.pending_count(), 0);
    assert_eq!(chain.public_key("Mallory"), None);
}

#[test]
fn only_open_gossip_accepts_registrations() {
    let (mut chain, authority, sender) = fixture();
    let mut message = packet(&chain, &sender, 0, 0);
    message.transaction = Transaction::registration("Nuovo".into(), &sender);
    for token in [None, Some("test-secret")] {
        let policy = RegistrationPolicy::from_config("admin", token).unwrap();
        assert_eq!(
            apply_transaction(&mut chain, message.clone(), &policy),
            Ok(TransactionResponse::Rejected)
        );
        assert_eq!(chain.pending_count(), 0);
    }
    assert_eq!(
        apply_transaction(&mut chain, message, &RegistrationPolicy::Open),
        Ok(TransactionResponse::Accepted)
    );
    assert_eq!(chain.public_key("Nuovo"), None);
    chain.seal_mempool("validator", &authority).unwrap();
    assert_eq!(chain.public_key("Nuovo"), Some(&sender.verifying_key()));
}

#[test]
fn a_full_pool_refuses_new_names_without_leaving_their_keys() {
    let (mut chain, _, sender) = fixture();
    for nonce in 0..1000 {
        let tx = Transaction::new_with_payload(
            "Alice".into(),
            "Alice".into(),
            0,
            nonce,
            Some("x".repeat(MAX_PAYLOAD_BYTES)),
            &sender,
        );
        if matches!(
            chain.queue_transaction(tx),
            Err(ChainError::MempoolFull { .. })
        ) {
            break;
        }
    }
    // Fill the leftover space with small transfers to leave no room for a registration.
    let mut nonce = chain.pending_count() as u64;
    while chain
        .queue_transaction(Transaction::new(
            "Alice".into(),
            "Bob".into(),
            0,
            nonce,
            &sender,
        ))
        .is_ok()
    {
        nonce += 1;
    }
    let before = chain.pending_count();
    let newcomer = SigningKey::from_bytes(&[4; 32]);
    let message = TransactionAnnouncement {
        genesis_hash: chain.genesis_hash().unwrap().into(),
        transaction: Transaction::registration("new-sensor".into(), &newcomer),
    };
    assert!(matches!(
        apply_transaction(&mut chain, message, &RegistrationPolicy::Open),
        Err(ChainError::MempoolFull { .. })
    ));
    assert!(chain.public_key("new-sensor").is_none());
    assert_eq!(chain.pending_count(), before);
}

#[tokio::test]
async fn a_follower_accepts_a_full_batch_without_trying_to_seal_it() {
    let (chain, _, sender) = fixture();
    let dir = TempDir::new().unwrap();
    let identity = NodeIdentity::load_or_create("follower".into(), dir.path().join("key")).unwrap();
    let store = ChainStore::new(dir.path().join("chain.json"));
    store.save(&chain).unwrap();
    let blockchain = Arc::new(Mutex::new(chain));
    let (announcer, mut announcements) = mpsc::channel(8);
    for nonce in 0..20 {
        let tx = Transaction::new_with_payload(
            "Alice".into(),
            "Alice".into(),
            0,
            nonce,
            Some("x".repeat(MAX_PAYLOAD_BYTES)),
            &sender,
        );
        ledger::submit(tx, &blockchain, &identity, &store, &announcer)
            .await
            .unwrap();
    }
    let chain = blockchain.lock().await;
    assert!(chain.is_worth_sealing());
    assert_eq!(chain.pending_count(), 20);
    assert_eq!(chain.blocks().len(), 1);
    assert!(announcements.try_recv().is_err());
}
