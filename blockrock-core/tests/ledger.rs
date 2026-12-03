use blockrock_core::block::Block;
use blockrock_core::blockchain::{Blockchain, ChainError, GenesisConfig, MINT_ACCOUNT};
use blockrock_core::transaction::Transaction;
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use std::collections::HashMap;

struct Fixture {
    chain: Blockchain,
    authority_key: SigningKey,
    alice_key: SigningKey,
}

fn fixture() -> Fixture {
    fixture_with(&[])
}

fn fixture_with(accounts: &[(&str, &SigningKey, u64)]) -> Fixture {
    let authority_key = SigningKey::generate(&mut OsRng);
    let alice_key = SigningKey::generate(&mut OsRng);
    let default = SigningKey::from_bytes(&[11; 32]).verifying_key();
    let mut allocation = HashMap::from([
        ("Alice".into(), (alice_key.verifying_key(), 100)),
        ("Bob".into(), (default, 50)),
        ("Charlie".into(), (default, 30)),
    ]);
    allocation.extend(
        accounts
            .iter()
            .map(|(name, key, amount)| (name.to_string(), (key.verifying_key(), *amount))),
    );
    let chain = Blockchain::new(
        GenesisConfig::new(
            "Node1".into(),
            HashMap::from([("Node1".into(), authority_key.verifying_key())]),
            allocation,
        )
        .unwrap(),
    );
    Fixture {
        chain,
        authority_key,
        alice_key,
    }
}

#[test]
fn valid_transfer_moves_balance_and_nonce() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();

    let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 40, 0, &alice_key);
    chain.add_block(vec![tx], "Node1", &authority_key).unwrap();

    assert_eq!(chain.balance_of("Alice"), 60);
    assert_eq!(chain.balance_of("Bob"), 90);
    assert_eq!(chain.next_nonce("Alice"), 1);
    assert!(chain.validate_chain());
}

#[test]
fn double_spend_inside_one_block_is_rejected() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();

    // Alice holds 100: each transfer is affordable on its own, the pair is not.
    let first = Transaction::new("Alice".to_string(), "Bob".to_string(), 100, 0, &alice_key);
    let second = Transaction::new(
        "Alice".to_string(),
        "Charlie".to_string(),
        100,
        1,
        &alice_key,
    );

    let error = chain
        .add_block(vec![first, second], "Node1", &authority_key)
        .unwrap_err();

    assert_eq!(
        error,
        ChainError::InsufficientFunds {
            sender: "Alice".to_string(),
            balance: 0,
            amount: 100,
        }
    );
    // The rejected block left no trace.
    assert_eq!(chain.blocks().len(), 1);
    assert_eq!(chain.balance_of("Alice"), 100);
}

#[test]
fn replaying_a_signed_transaction_is_rejected() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();

    let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 0, &alice_key);
    chain
        .add_block(vec![tx.clone()], "Node1", &authority_key)
        .unwrap();

    // Same bytes, resubmitted: the nonce has already been consumed.
    let error = chain
        .add_block(vec![tx], "Node1", &authority_key)
        .unwrap_err();
    assert!(matches!(error, ChainError::DuplicateTransaction(_)));

    // A fresh signature on a stale nonce is rejected too.
    let stale = Transaction::new(
        "Alice".to_string(),
        "Charlie".to_string(),
        10,
        0,
        &alice_key,
    );
    let error = chain
        .add_block(vec![stale], "Node1", &authority_key)
        .unwrap_err();
    assert_eq!(
        error,
        ChainError::InvalidNonce {
            sender: "Alice".to_string(),
            expected: 1,
            found: 0,
        }
    );
    assert_eq!(chain.balance_of("Alice"), 90);
}

#[test]
fn an_unauthorized_node_cannot_seal_a_block() {
    let Fixture {
        mut chain,
        alice_key,
        ..
    } = fixture();
    let intruder_key = SigningKey::generate(&mut OsRng);

    let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 1, 0, &alice_key);
    let error = chain
        .add_block(vec![tx.clone()], "Intruder", &intruder_key)
        .unwrap_err();
    assert_eq!(
        error,
        ChainError::UnauthorizedAuthority("Intruder".to_string())
    );

    // Nor can it borrow an authorized name it holds no key for.
    let error = chain
        .add_block(vec![tx], "Node1", &intruder_key)
        .unwrap_err();
    assert_eq!(error, ChainError::AuthorityKeyMismatch("Node1".to_string()));
    assert_eq!(chain.blocks().len(), 1);
}

#[test]
fn a_forged_transaction_signature_is_rejected() {
    let Fixture {
        mut chain,
        authority_key,
        ..
    } = fixture();
    let forger_key = SigningKey::generate(&mut OsRng);

    // Signed by someone else, but claiming to be from Alice.
    let forged = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 0, &forger_key);
    let error = chain
        .add_block(vec![forged], "Node1", &authority_key)
        .unwrap_err();
    assert!(matches!(error, ChainError::InvalidSignature(_)));
}

#[test]
fn tampering_with_a_stored_block_breaks_validation() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();

    let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 0, &alice_key);
    chain.add_block(vec![tx], "Node1", &authority_key).unwrap();
    assert!(chain.validate_chain());

    let mut tampered = chain.get_blocks();
    tampered[1].transactions[0].amount = 90;
    let mut follower = Blockchain::new(chain.genesis_config().clone());
    assert_eq!(
        follower.try_adopt_chain(tampered),
        Err(ChainError::CorruptedHash(1))
    );
}

#[test]
fn an_unsealed_block_is_refused() {
    let Fixture {
        mut chain,
        alice_key,
        ..
    } = fixture();

    let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 0, &alice_key);
    let unsealed = Block::new(
        1,
        vec![tx],
        chain.blocks()[0].hash.clone(),
        "Node1".to_string(),
    );

    assert_eq!(
        chain.try_append_block(unsealed),
        Err(ChainError::UnsealedBlock(1))
    );
}

#[test]
fn a_peer_block_is_appended_when_it_is_valid() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();

    let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 25, 0, &alice_key);
    let block = Block::sealed(
        1,
        vec![tx],
        chain.blocks()[0].hash.clone(),
        "Node1".to_string(),
        &authority_key,
    );

    chain.try_append_block(block).unwrap();
    assert_eq!(chain.balance_of("Alice"), 75);

    // A second block claiming the same height no longer links to the tip.
    let stale = Block::sealed(
        1,
        Vec::new(),
        chain.blocks()[0].hash.clone(),
        "Node1".to_string(),
        &authority_key,
    );
    assert_eq!(
        chain.try_append_block(stale),
        Err(ChainError::WrongIndex {
            expected: 2,
            found: 1
        })
    );
}

#[test]
fn a_longer_valid_chain_is_adopted() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();

    let mut peer = Blockchain::new(chain.genesis_config().clone());

    // Two nodes built from the same allocation share the same genesis.
    assert_eq!(chain.genesis_hash(), peer.genesis_hash());

    for nonce in 0..2 {
        let tx = Transaction::new(
            "Alice".to_string(),
            "Bob".to_string(),
            10,
            nonce,
            &alice_key,
        );
        peer.add_block(vec![tx], "Node1", &authority_key).unwrap();
    }

    assert!(chain.try_adopt_chain(peer.get_blocks()).unwrap());
    assert_eq!(chain.blocks().len(), 3);
    assert_eq!(chain.balance_of("Alice"), 80);
    assert_eq!(chain.next_nonce("Alice"), 2);
    // The rebuilt index answers for transactions that arrived with the chain.
    let id = peer.blocks()[1].transactions[0].id.clone();
    assert_eq!(chain.get_transaction(&id).unwrap().id, id);

    // Adopting the same chain again changes nothing: it is no longer longer.
    assert!(!chain.try_adopt_chain(peer.get_blocks()).unwrap());
}

#[test]
fn a_chain_from_another_network_is_refused() {
    let Fixture { mut chain, .. } = fixture();

    let stranger_key = SigningKey::generate(&mut OsRng);
    let mut stranger = Blockchain::new(
        GenesisConfig::single("OtherNode".into(), stranger_key.verifying_key()).unwrap(),
    );
    stranger
        .add_block(Vec::new(), "OtherNode", &stranger_key)
        .unwrap();
    stranger
        .add_block(Vec::new(), "OtherNode", &stranger_key)
        .unwrap();

    assert_eq!(
        chain.try_adopt_chain(stranger.get_blocks()),
        Err(ChainError::GenesisMismatch)
    );
    assert_eq!(chain.blocks().len(), 1);
}

#[test]
fn a_longer_chain_sealed_by_an_unknown_authority_is_refused() {
    let Fixture { mut chain, .. } = fixture();
    let attacker = SigningKey::generate(&mut OsRng);
    let mut blocks = chain.get_blocks();
    blocks.push(Block::sealed(
        1,
        vec![],
        blocks[0].hash.clone(),
        "Node1".into(),
        &attacker,
    ));
    assert_eq!(
        chain.try_adopt_chain(blocks),
        Err(ChainError::InvalidSeal(1))
    );
    assert_eq!(chain.blocks().len(), 1);
}

#[test]
fn two_authorities_can_both_seal_blocks() {
    let alice = SigningKey::generate(&mut OsRng);
    let bob = SigningKey::generate(&mut OsRng);

    // Bootstrap a chain with two authorities at genesis.
    let mut initial = HashMap::new();
    initial.insert("Alice".to_string(), alice.verifying_key());
    initial.insert("Bob".to_string(), bob.verifying_key());

    let mut chain =
        Blockchain::new(GenesisConfig::new("Alice".into(), initial, HashMap::new()).unwrap());

    // Alice seals a block.
    chain.add_block(Vec::new(), "Alice", &alice).unwrap();
    assert_eq!(chain.blocks().len(), 2);

    // Bob seals the next block.
    chain.add_block(Vec::new(), "Bob", &bob).unwrap();
    assert_eq!(chain.blocks().len(), 3);

    // Both authorities are recognised.
    assert!(chain.authority_key("Alice").is_some());
    assert!(chain.authority_key("Bob").is_some());
    assert!(chain.validate_chain());
}

// --- Letture ancorate: transazioni che portano un dato firmato -------------

#[test]
fn a_reading_is_signed_together_with_the_rest_of_the_transaction() {
    let sensor = SigningKey::generate(&mut OsRng);
    let reading = Transaction::new_with_payload(
        "termometro".to_string(),
        "termometro".to_string(),
        0,
        0,
        Some("22.5".to_string()),
        &sensor,
    );

    assert_eq!(reading.payload.as_deref(), Some("22.5"));
    assert!(reading.verify(&sensor.verifying_key()));
}

#[test]
fn a_reading_altered_after_signing_is_rejected() {
    let sensor = SigningKey::generate(&mut OsRng);
    let mut reading = Transaction::new_with_payload(
        "termometro".to_string(),
        "termometro".to_string(),
        0,
        0,
        Some("22.5".to_string()),
        &sensor,
    );

    // Chi intercetta la lettura la ritocca lasciando intatta la firma.
    reading.payload = Some("35.0".to_string());

    assert!(!reading.has_valid_id(), "l'id non copre piu' il contenuto");
    assert!(!reading.verify(&sensor.verifying_key()));
}

#[test]
fn an_empty_reading_is_not_the_same_as_no_reading() {
    let none = Transaction::unsigned("a".to_string(), "b".to_string(), 1, 0);
    let empty = Transaction::unsigned_with_payload(
        "a".to_string(),
        "b".to_string(),
        1,
        0,
        Some(String::new()),
    );
    assert_ne!(
        none.signing_payload(),
        empty.signing_payload(),
        "None e Some(\"\") devono produrre byte diversi"
    );
    assert_ne!(none.id, empty.id);
}

#[test]
fn a_transaction_without_payload_signs_exactly_the_bytes_it_signed_before() {
    // Retrocompatibilita': i byte firmati da una transazione senza payload non
    // devono cambiare, altrimenti ogni catena gia' sigillata diventa invalida.
    let plain = Transaction::unsigned("Alice".to_string(), "Bob".to_string(), 30, 7);
    let bytes = plain.signing_payload();

    let domain = b"blockrock.transaction.v1".len();
    let expected = domain + (8 + "Alice".len()) + (8 + "Bob".len()) + 8 + 8;
    assert_eq!(
        bytes.len(),
        expected,
        "nessun byte in piu' deve essere aggiunto quando il payload e' assente"
    );
}

#[test]
fn an_anchored_reading_moves_no_value_but_stays_on_chain() {
    let sensor = SigningKey::generate(&mut OsRng);
    let Fixture {
        mut chain,
        authority_key,
        ..
    } = fixture_with(&[("termometro", &sensor, 0)]);

    let before = chain.balance_of("termometro");

    let reading = Transaction::new_with_payload(
        "termometro".to_string(),
        "termometro".to_string(),
        0,
        0,
        Some("22.5".to_string()),
        &sensor,
    );
    let id = reading.id.clone();
    chain.queue_transaction(reading).unwrap();
    chain
        .seal_mempool("Node1", &authority_key)
        .unwrap()
        .expect("il blocco deve essere sigillato");

    assert_eq!(
        before,
        chain.balance_of("termometro"),
        "una lettura non deve muovere valore"
    );

    let stored = chain
        .get_transaction(&id)
        .expect("la lettura deve essere in catena");
    assert_eq!(stored.payload.as_deref(), Some("22.5"));
    assert!(chain.validate().is_ok());
}

// --- Batching: piu' transazioni in un blocco solo ---------------------------

fn sensors(count: usize) -> Vec<(String, SigningKey)> {
    (0..count)
        .map(|i| (format!("sensore{i}"), SigningKey::generate(&mut OsRng)))
        .collect()
}

fn allocation(sensors: &[(String, SigningKey)]) -> Vec<(&str, &SigningKey, u64)> {
    sensors
        .iter()
        .map(|(name, key)| (name.as_str(), key, 0))
        .collect()
}

#[test]
fn many_transactions_share_a_single_block() {
    let senders = sensors(10);
    let Fixture {
        mut chain,
        authority_key,
        ..
    } = fixture_with(&allocation(&senders));

    for (name, key) in &senders {
        let reading = Transaction::new_with_payload(
            name.clone(),
            name.clone(),
            0,
            0,
            Some("22.5".to_string()),
            key,
        );
        chain.queue_transaction(reading).unwrap();
    }

    assert_eq!(
        chain.pending_count(),
        10,
        "tutte in attesa, nessuna sigillata"
    );
    assert!(
        !chain.is_worth_sealing(),
        "dieci letture non bastano a riempire un lotto"
    );

    let blocks_before = chain.blocks().len();
    chain
        .seal_mempool("Node1", &authority_key)
        .unwrap()
        .expect("il tick deve chiudere il blocco");

    assert_eq!(
        chain.blocks().len(),
        blocks_before + 1,
        "un blocco solo, non dieci"
    );
    assert_eq!(chain.blocks().last().unwrap().transactions.len(), 10);
    assert_eq!(chain.pending_count(), 0);
    assert_eq!(chain.pending_weight(), 0, "il peso segue il contenuto");
    assert!(chain.validate().is_ok());
}

#[test]
fn a_full_batch_asks_to_be_sealed() {
    let senders = sensors(32);
    let Fixture { mut chain, .. } = fixture_with(&allocation(&senders));

    for (name, key) in senders {
        // Payload al massimo consentito, per riempire in fretta.
        let reading = Transaction::new_with_payload(
            name.clone(),
            name,
            0,
            0,
            Some("x".repeat(blockrock_core::transaction::MAX_PAYLOAD_BYTES)),
            &key,
        );
        chain.queue_transaction(reading).unwrap();
        if chain.is_worth_sealing() {
            break;
        }
    }

    assert!(chain.pending_weight() >= blockrock_core::mempool::SEAL_THRESHOLD_BYTES);
}

// --- I due tetti che la soglia rende necessari ------------------------------

#[test]
fn a_payload_over_the_limit_never_reaches_the_mempool() {
    let key = SigningKey::generate(&mut OsRng);
    let Fixture { mut chain, .. } = fixture_with(&[("verboso", &key, 0)]);

    let too_big = Transaction::new_with_payload(
        "verboso".to_string(),
        "verboso".to_string(),
        0,
        0,
        Some("x".repeat(blockrock_core::transaction::MAX_PAYLOAD_BYTES + 1)),
        &key,
    );

    match chain.queue_transaction(too_big) {
        Err(ChainError::PayloadTooLarge { size, max, .. }) => {
            assert_eq!(size, max + 1);
        }
        other => panic!("atteso PayloadTooLarge, ottenuto {:?}", other),
    }
}

#[test]
fn a_block_from_a_peer_cannot_smuggle_an_oversized_payload() {
    // Il tetto e' una regola di consenso: un peer che ci manda un blocco gia'
    // sigillato non deve poter aggirare il controllo dell'API.
    let key = SigningKey::generate(&mut OsRng);
    let Fixture {
        mut chain,
        authority_key,
        ..
    } = fixture_with(&[("verboso", &key, 0)]);

    let too_big = Transaction::new_with_payload(
        "verboso".to_string(),
        "verboso".to_string(),
        0,
        0,
        Some("x".repeat(blockrock_core::transaction::MAX_PAYLOAD_BYTES + 1)),
        &key,
    );

    let result = chain.add_block(vec![too_big], "Node1", &authority_key);
    assert!(
        matches!(result, Err(ChainError::PayloadTooLarge { .. })),
        "la validazione della catena deve rifiutarlo, non solo l'API: {:?}",
        result
    );
}

#[test]
fn the_mempool_refuses_more_than_it_can_hold() {
    let senders = sensors(256);
    let Fixture { mut chain, .. } = fixture_with(&allocation(&senders));
    let filler = "x".repeat(blockrock_core::transaction::MAX_PAYLOAD_BYTES);
    let rejection = senders
        .into_iter()
        .find_map(|(name, key)| {
            let reading =
                Transaction::new_with_payload(name.clone(), name, 0, 0, Some(filler.clone()), &key);
            chain.queue_transaction(reading).err()
        })
        .expect("il mempool deve saturarsi");

    assert!(
        matches!(rejection, ChainError::MempoolFull { .. }),
        "atteso MempoolFull, ottenuto {:?}",
        rejection
    );
    assert!(
        chain.pending_weight() <= blockrock_core::mempool::MAX_MEMPOOL_BYTES,
        "il pool non deve superare il proprio tetto"
    );
}

#[test]
fn one_sender_can_queue_a_sequence_in_the_same_block() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();

    // Tre trasferimenti di fila, senza aspettare un blocco fra l'uno e
    // l'altro: i nonce proseguono contando anche la coda.
    for nonce in 0..3 {
        let tx = Transaction::new(
            "Alice".to_string(),
            "Bob".to_string(),
            10,
            nonce,
            &alice_key,
        );
        chain
            .queue_transaction(tx)
            .unwrap_or_else(|e| panic!("nonce {} rifiutato: {}", nonce, e));
    }
    assert_eq!(chain.pending_count(), 3);

    chain
        .seal_mempool("Node1", &authority_key)
        .unwrap()
        .unwrap();

    assert_eq!(chain.blocks().last().unwrap().transactions.len(), 3);
    assert_eq!(chain.balance_of("Alice"), 70);
    assert_eq!(chain.balance_of("Bob"), 80);
    assert_eq!(chain.next_nonce("Alice"), 3);
    assert!(chain.validate().is_ok());
}

#[test]
fn a_queued_sequence_still_cannot_overspend() {
    let Fixture {
        mut chain,
        alice_key,
        ..
    } = fixture();

    // Alice ha 100. Due da 60 in coda sono 120: il secondo non deve passare,
    // anche se preso da solo sarebbe coperto dal saldo in catena.
    let first = Transaction::new("Alice".to_string(), "Bob".to_string(), 60, 0, &alice_key);
    chain.queue_transaction(first).unwrap();

    let second = Transaction::new("Alice".to_string(), "Bob".to_string(), 60, 1, &alice_key);
    assert!(
        matches!(
            chain.queue_transaction(second),
            Err(ChainError::InsufficientFunds { .. })
        ),
        "la coda dello stesso mittente deve contare nei fondi disponibili"
    );
}

#[test]
fn a_gap_in_the_sequence_is_still_refused() {
    let Fixture {
        mut chain,
        alice_key,
        ..
    } = fixture();

    let first = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 0, &alice_key);
    chain.queue_transaction(first).unwrap();

    // Salta il nonce 1: la sequenza deve restare contigua.
    let skipped = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 2, &alice_key);
    assert!(matches!(
        chain.queue_transaction(skipped),
        Err(ChainError::InvalidNonce {
            expected: 1,
            found: 2,
            ..
        })
    ));
}

#[test]
fn a_peer_block_removes_confirmed_transactions_and_keeps_their_successors() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();
    let first = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 0, &alice_key);
    let second = Transaction::new("Alice".to_string(), "Bob".to_string(), 20, 1, &alice_key);
    chain.queue_transaction(first.clone()).unwrap();
    chain.queue_transaction(second.clone()).unwrap();

    let block = Block::sealed(
        1,
        vec![first.clone()],
        chain.blocks()[0].hash.clone(),
        "Node1".to_string(),
        &authority_key,
    );
    chain.try_append_block(block).unwrap();

    assert_eq!(chain.pending_count(), 1);
    assert_eq!(chain.pending_weight(), second.weight());
    assert_eq!(chain.pending_transactions().next(), Some(&second));
    assert_eq!(chain.get_transaction(&first.id), Some(first));
    chain
        .seal_mempool("Node1", &authority_key)
        .unwrap()
        .unwrap();
    assert_eq!(chain.balance_of("Alice"), 70);
    assert_eq!(chain.next_nonce("Alice"), 2);
    assert_eq!(chain.pending_count(), 0);
    assert!(chain.validate_chain());
}

#[test]
fn a_conflicting_peer_block_drops_unaffordable_sequences_but_keeps_other_senders() {
    let bob_key = SigningKey::generate(&mut OsRng);
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture_with(&[("Bob", &bob_key, 50)]);
    for (nonce, amount) in [(0, 10), (1, 30), (2, 10)] {
        chain
            .queue_transaction(Transaction::new(
                "Alice".to_string(),
                "Charlie".to_string(),
                amount,
                nonce,
                &alice_key,
            ))
            .unwrap();
    }
    let independent = Transaction::new("Bob".to_string(), "Charlie".to_string(), 5, 0, &bob_key);
    chain.queue_transaction(independent.clone()).unwrap();

    // This alternative nonce 0 leaves Alice with only 10. Her queued nonce 1
    // can no longer pay 30; nonce 2 must then be removed because of the gap.
    let conflict = Transaction::new(
        "Alice".to_string(),
        "Charlie".to_string(),
        90,
        0,
        &alice_key,
    );
    let block = Block::sealed(
        1,
        vec![conflict],
        chain.blocks()[0].hash.clone(),
        "Node1".to_string(),
        &authority_key,
    );
    chain.try_append_block(block).unwrap();

    assert_eq!(chain.pending_count(), 1);
    assert_eq!(chain.pending_weight(), independent.weight());
    assert_eq!(chain.pending_transactions().next(), Some(&independent));
    chain
        .seal_mempool("Node1", &authority_key)
        .unwrap()
        .unwrap();
    assert_eq!(chain.next_nonce("Alice"), 1);
    assert_eq!(chain.next_nonce("Bob"), 1);
    assert!(chain.validate_chain());
}

#[test]
fn adopting_a_chain_revalidates_the_pending_sequence() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();
    let mut peer = chain.clone();
    let first = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 0, &alice_key);
    let second = Transaction::new("Alice".to_string(), "Bob".to_string(), 20, 1, &alice_key);
    chain.queue_transaction(first.clone()).unwrap();
    chain.queue_transaction(second.clone()).unwrap();
    peer.add_block(vec![first], "Node1", &authority_key)
        .unwrap();
    peer.add_block(Vec::new(), "Node1", &authority_key).unwrap();

    assert!(chain.try_adopt_chain(peer.get_blocks()).unwrap());
    assert_eq!(chain.pending_count(), 1);
    assert_eq!(chain.pending_weight(), second.weight());
    assert_eq!(chain.pending_transactions().next(), Some(&second));
    chain
        .seal_mempool("Node1", &authority_key)
        .unwrap()
        .unwrap();
    assert_eq!(chain.balance_of("Alice"), 70);
    assert_eq!(chain.next_nonce("Alice"), 2);
    assert!(chain.validate_chain());
}

#[test]
fn rejected_peer_blocks_and_snapshots_leave_the_mempool_unchanged() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();
    let pending = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 0, &alice_key);
    chain.queue_transaction(pending.clone()).unwrap();
    let unsealed = Block::new(
        1,
        vec![pending.clone()],
        chain.blocks()[0].hash.clone(),
        "Node1".to_string(),
    );
    assert_eq!(
        chain.try_append_block(unsealed),
        Err(ChainError::UnsealedBlock(1))
    );
    assert_eq!(chain.pending_count(), 1);
    assert_eq!(chain.pending_weight(), pending.weight());
    assert_eq!(chain.pending_transactions().next(), Some(&pending));

    let mut peer = chain.clone();
    peer.add_block(vec![pending.clone()], "Node1", &authority_key)
        .unwrap();
    let mut blocks = peer.get_blocks();
    blocks[1].hash = "tampered".to_string();
    assert_eq!(
        chain.try_adopt_chain(blocks),
        Err(ChainError::CorruptedHash(1))
    );
    assert_eq!(chain.pending_count(), 1);
    assert_eq!(chain.pending_weight(), pending.weight());
    assert_eq!(chain.pending_transactions().next(), Some(&pending));
    assert_eq!(chain.blocks().len(), 1);
    assert_eq!(chain.balance_of("Alice"), 100);
    assert_eq!(chain.next_nonce("Alice"), 0);
}

#[test]
fn a_failed_seal_preserves_transactions_for_a_later_retry() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();
    let pending = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 0, &alice_key);
    chain.queue_transaction(pending.clone()).unwrap();
    let intruder = SigningKey::generate(&mut OsRng);

    assert_eq!(
        chain.seal_mempool("Intruder", &intruder),
        Err(ChainError::UnauthorizedAuthority("Intruder".to_string()))
    );
    assert_eq!(chain.pending_count(), 1);
    assert_eq!(chain.pending_weight(), pending.weight());
    assert_eq!(chain.pending_transactions().next(), Some(&pending));
    assert_eq!(
        chain.seal_mempool("Node1", &intruder),
        Err(ChainError::AuthorityKeyMismatch("Node1".to_string()))
    );
    assert_eq!(chain.pending_count(), 1);
    assert_eq!(chain.pending_weight(), pending.weight());
    assert_eq!(chain.pending_transactions().next(), Some(&pending));

    assert_eq!(chain.seal_mempool("Node1", &authority_key), Ok(Some(1)));
    assert_eq!(chain.get_transaction(&pending.id), Some(pending));
    assert_eq!(chain.pending_count(), 0);
    assert_eq!(chain.pending_weight(), 0);
    assert!(chain.validate_chain());
}

#[test]
fn the_mint_account_cannot_enter_the_mempool() {
    let Fixture { mut chain, .. } = fixture();
    let key = SigningKey::generate(&mut OsRng);
    let mint = Transaction::new(MINT_ACCOUNT.to_string(), "Alice".to_string(), 10, 0, &key);

    assert_eq!(
        chain.queue_transaction(mint),
        Err(ChainError::ReservedSender(MINT_ACCOUNT.to_string()))
    );
    assert_eq!(chain.pending_count(), 0);
    assert_eq!(chain.pending_weight(), 0);
}

#[test]
fn genesis_commits_every_account_and_authority_and_only_indexes_real_transactions() {
    let a = SigningKey::from_bytes(&[1; 32]).verifying_key();
    let b = SigningKey::from_bytes(&[2; 32]).verifying_key();
    let root = |authorities: &[(&str, _)], accounts: &[(&str, _, u64)]| {
        Blockchain::new(
            GenesisConfig::new(
                "Node1".into(),
                authorities
                    .iter()
                    .map(|(name, key)| (name.to_string(), *key))
                    .collect(),
                accounts
                    .iter()
                    .map(|(name, key, amount)| (name.to_string(), (*key, *amount)))
                    .collect(),
            )
            .unwrap(),
        )
    };
    let authorities = [("Node1", a), ("Node2", b)];
    let accounts = [("z", a, 17), ("è", b, 0)];
    let chain = root(&authorities, &accounts);
    let hash = chain.genesis_hash();
    assert_eq!(
        hash,
        root(
            &[authorities[1], authorities[0]],
            &[accounts[1], accounts[0]]
        )
        .genesis_hash()
    );
    assert_ne!(
        hash,
        root(&authorities, &[("z", a, 18), accounts[1]]).genesis_hash()
    );
    assert_ne!(
        hash,
        root(&authorities, &[("z", b, 17), accounts[1]]).genesis_hash()
    );
    assert_ne!(hash, root(&authorities, &accounts[..1]).genesis_hash());
    assert_ne!(
        hash,
        root(&[("Node1", a), ("Node2", a)], &accounts).genesis_hash()
    );
    assert_ne!(
        hash,
        root(&[("Node1", a), ("Node3", b)], &accounts).genesis_hash()
    );
    assert_ne!(hash, root(&authorities[..1], &accounts).genesis_hash());
    let record = &chain.blocks()[0].transactions[0];
    assert!(chain.get_transaction(&record.id).is_none());
    assert_eq!(
        chain.get_balances(),
        vec![("z".into(), 17), ("è".into(), 0)]
    );
    assert!(root(&authorities, &[]).get_balances().is_empty());
    assert!(GenesisConfig::new(
        "Node1".into(),
        HashMap::from([("Node1".into(), a)]),
        HashMap::from([("System".into(), (a, 0))])
    )
    .is_err());
    assert!(GenesisConfig::new(
        "Node1".into(),
        HashMap::from([("Node1".into(), a)]),
        HashMap::from([("Node1".into(), (a, 0))])
    )
    .is_err());
}

#[test]
fn a_registration_cannot_take_a_funded_account_or_bypass_proof_of_possession() {
    use blockrock_core::genesis::{GENESIS_RECORD, REGISTRY_ACCOUNT};
    let Fixture {
        mut chain,
        authority_key,
        ..
    } = fixture();
    let mallory = SigningKey::from_bytes(&[13; 32]);
    let owner = SigningKey::from_bytes(&[14; 32]);
    let forged = Transaction::signed_registration(
        "New".into(),
        &owner.verifying_key(),
        Transaction::registration("New".into(), &mallory)
            .signature
            .unwrap(),
    );
    let mut invalid = vec![Transaction::registration("Alice".into(), &mallory), forged];
    invalid.extend(
        [
            MINT_ACCOUNT,
            REGISTRY_ACCOUNT,
            GENESIS_RECORD,
            "Node1",
            "",
            " spaced ",
        ]
        .into_iter()
        .map(|name| Transaction::registration(name.into(), &mallory)),
    );
    invalid.push(Transaction::registration("a".repeat(129), &mallory));
    for tx in invalid {
        assert!(chain.queue_transaction(tx.clone()).is_err());
        assert!(chain.add_block(vec![tx], "Node1", &authority_key).is_err());
    }
    assert_eq!(chain.balance_of("Alice"), 100);
    assert_eq!(chain.pending_count(), 0);
    assert_eq!(chain.blocks().len(), 1);
    let unauthorized = Transaction::new("Alice".into(), "Bob".into(), 100, 0, &mallory);
    assert!(matches!(
        chain.queue_transaction(unauthorized),
        Err(ChainError::InvalidSignature(_))
    ));

    let registration = Transaction::registration("New".into(), &owner);
    let competing = Transaction::registration("New".into(), &mallory);
    chain.queue_transaction(registration.clone()).unwrap();
    assert_eq!(chain.public_key("New"), None);
    assert!(matches!(
        chain.queue_transaction(competing.clone()),
        Err(ChainError::AccountAlreadyRegistered(_))
    ));
    assert!(matches!(
        chain.add_block(
            vec![registration.clone(), competing.clone()],
            "Node1",
            &authority_key
        ),
        Err(ChainError::AccountAlreadyRegistered(_))
    ));
    chain.seal_mempool("Node1", &authority_key).unwrap();
    assert_eq!(chain.get_transaction(&registration.id), Some(registration));
    assert_eq!(chain.public_key("New"), Some(&owner.verifying_key()));
    assert_eq!(chain.next_nonce("New"), 0);
    assert_eq!(chain.balance_of("New"), 0);
    assert!(chain.queue_transaction(competing).is_err());
}

#[test]
fn transfers_and_mint_require_a_previously_registered_recipient() {
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture();
    let unknown = ChainError::UnknownReceiver("New".into());
    let transfer = Transaction::new("Alice".into(), "New".into(), 7, 0, &alice_key);
    let mint = Transaction::unsigned(MINT_ACCOUNT.into(), "New".into(), 3, 0);
    for tx in [transfer.clone(), mint.clone()] {
        assert_eq!(chain.queue_transaction(tx.clone()), Err(unknown.clone()));
        assert_eq!(
            chain.add_block(vec![tx.clone()], "Node1", &authority_key),
            Err(unknown.clone())
        );
        let mut blocks = chain.get_blocks();
        blocks.push(Block::sealed(
            1,
            vec![tx],
            blocks[0].hash.clone(),
            "Node1".into(),
            &authority_key,
        ));
        assert_eq!(chain.try_adopt_chain(blocks), Err(unknown.clone()));
    }
    assert_eq!(chain.balance_of("Alice"), 100);
    assert_eq!(chain.next_nonce("Alice"), 0);
    assert_eq!(chain.pending_count(), 0);
    assert_eq!(chain.public_key("New"), None);

    let new = SigningKey::from_bytes(&[14; 32]);
    let registration = Transaction::registration("New".into(), &new);
    assert_eq!(
        chain.add_block(
            vec![registration.clone(), mint.clone()],
            "Node1",
            &authority_key
        ),
        Err(unknown)
    );
    chain
        .add_block(vec![registration], "Node1", &authority_key)
        .unwrap();
    chain
        .add_block(vec![transfer, mint], "Node1", &authority_key)
        .unwrap();
    assert_eq!(chain.balance_of("New"), 10);
    assert_eq!(chain.next_nonce("New"), 0);
    assert!(!chain
        .get_balances()
        .iter()
        .any(|(name, _)| name == MINT_ACCOUNT));
    let to_system = Transaction::new("Alice".into(), MINT_ACCOUNT.into(), 1, 1, &alice_key);
    assert!(matches!(
        chain.queue_transaction(to_system),
        Err(ChainError::UnknownReceiver(_))
    ));
}

#[test]
fn the_complete_genesis_must_match_and_its_record_cannot_be_replayed() {
    let Fixture {
        mut chain,
        authority_key,
        ..
    } = fixture();
    let mut blocks = chain.get_blocks();
    let record = blocks[0].transactions[0].clone();
    assert!(chain
        .add_block(vec![record], "Node1", &authority_key)
        .is_err());
    blocks.push(Block::sealed(
        1,
        vec![],
        blocks[0].hash.clone(),
        "Node1".into(),
        &authority_key,
    ));
    blocks[0].transactions.clear();
    assert_eq!(
        chain.try_adopt_chain(blocks),
        Err(ChainError::GenesisMismatch)
    );
}

#[test]
fn the_mempool_checks_aggregate_credits_when_a_genesis_balance_is_near_u64_max() {
    let bob = SigningKey::from_bytes(&[13; 32]);
    let Fixture {
        mut chain,
        authority_key,
        alice_key,
    } = fixture_with(&[("Bob", &bob, u64::MAX - 1)]);
    let payment = Transaction::new("Alice".into(), "Bob".into(), 1, 0, &alice_key);
    chain.queue_transaction(payment).unwrap();
    let overflow = Transaction::new("Alice".into(), "Bob".into(), 1, 1, &alice_key);
    assert_eq!(
        chain.queue_transaction(overflow),
        Err(ChainError::BalanceOverflow("Bob".into()))
    );
    chain.seal_mempool("Node1", &authority_key).unwrap();
    assert_eq!(chain.balance_of("Bob"), u64::MAX);
}
