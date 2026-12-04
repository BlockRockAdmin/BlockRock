#[path = "../../examples/support/replay_profile.rs"]
mod replay_profile;

use std::fs;
use std::path::Path;

use blockrock_core::audit;
use blockrock_core::block::Block;
use blockrock_core::blockchain::{Blockchain, ChainError, GenesisConfig};
use blockrock_core::transaction::{Transaction, MAX_PAYLOAD_BYTES};
use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use serde::Serialize;
use serde_json::{json, Value};

use super::{fixture_dir, invalid_replays, registration_block, seal, Sample, AUTHORITY_A};

const ACCOUNT_LIMIT: usize = 8192;

#[derive(Serialize)]
struct Case {
    name: &'static str,
    brau: String,
    profile: String,
    outcome: &'static str,
    block_index: Option<u32>,
    blocks: u32,
}

struct Corpus<'a> {
    directory: &'a Path,
    snapshot: tempfile::NamedTempFile,
    cases: Vec<Case>,
}

impl Corpus<'_> {
    fn case(&mut self, name: &'static str, blocks: &[Block], config: &Value) {
        self.add(name, blocks, config, None);
    }

    fn add(
        &mut self,
        name: &'static str,
        blocks: &[Block],
        config: &Value,
        account_limit_at: Option<u32>,
    ) {
        let (profile, genesis) =
            replay_profile::convert(&serde_json::to_vec(config).unwrap()).unwrap();
        let oracle = self.replay(blocks, &genesis);
        let (outcome, block_index) = if let Some(position) = account_limit_at {
            assert_eq!(oracle, ("ok", None), "{name}");
            ("account_limit", Some(position))
        } else {
            oracle
        };

        // BRAU v1 export checks framing and integrity. The separate replay
        // above supplies the v2 expectation, including invalid ledger states.
        let export_profile = audit::TrustedProfile::from_json(
            &serde_json::to_vec(&json!({
                "genesis_hash": blocks[0].hash,
                "authorities": config["authorities"]
            }))
            .unwrap(),
        )
        .unwrap();
        let export = audit::export(blocks, &export_profile).unwrap();
        let brau = format!("{name}.brau");
        let v1_fixture = fixture_dir().join(&brau);
        if v1_fixture.is_file() {
            assert_eq!(export, fs::read(v1_fixture).unwrap(), "{name}");
        }
        let brpf = format!("{name}.brpf");
        fs::write(self.directory.join(&brau), export).unwrap();
        fs::write(self.directory.join(&brpf), profile).unwrap();
        self.cases.push(Case {
            name,
            brau,
            profile: brpf,
            outcome,
            block_index,
            blocks: block_index.unwrap_or(blocks.len() as u32),
        });
    }

    fn replay(&self, blocks: &[Block], genesis: &GenesisConfig) -> (&'static str, Option<u32>) {
        // Prefixes localize the first failing block even when ChainError only
        // carries a transaction ID or account name. Loading uses node replay.
        for (index, _) in blocks.iter().enumerate() {
            let path = self.snapshot.path();
            fs::write(
                path,
                serde_json::to_vec(&json!({
                    "version": 1,
                    "blocks": &blocks[..=index]
                }))
                .unwrap(),
            )
            .unwrap();
            if let Err(error) = Blockchain::load_from_file(path, genesis.clone()) {
                let error = error
                    .get_ref()
                    .unwrap()
                    .downcast_ref::<ChainError>()
                    .unwrap();
                return (outcome(error), Some(index as u32));
            }
        }
        ("ok", None)
    }
}

pub(super) fn outcome(error: &ChainError) -> &'static str {
    match error {
        ChainError::GenesisMismatch => "genesis",
        ChainError::UnknownReceiver(_) => "unknown_receiver",
        ChainError::UnknownSender(_) => "unknown_sender",
        ChainError::InvalidRegistration(_) => "invalid_registration",
        ChainError::AccountAlreadyRegistered(_) => "account_already_registered",
        ChainError::NonceOverflow(_) => "nonce_overflow",
        ChainError::BalanceOverflow(_) => "balance_overflow",
        ChainError::DuplicateTransaction(_) => "duplicate_transaction",
        ChainError::TamperedTransaction(_) => "transaction_id",
        ChainError::InvalidSignature(_) => "invalid_signature",
        ChainError::InvalidNonce { .. } => "invalid_nonce",
        ChainError::InsufficientFunds { .. } => "insufficient_funds",
        ChainError::PayloadTooLarge { .. } => "payload_too_large",
        other => panic!("unexpected replay error: {other:?}"),
    }
}

fn mint(name: &str, amount: u64) -> Transaction {
    Transaction::unsigned("System".into(), name.into(), amount, 0)
}

#[test]
fn generate_replay_corpus() {
    let temporary = tempfile::tempdir().unwrap();
    let persistent = std::env::var_os("BLOCKROCK_REPLAY_CORPUS");
    let directory = persistent.as_deref().map_or(temporary.path(), Path::new);
    let mut corpus = Corpus {
        directory,
        snapshot: tempfile::NamedTempFile::new_in(temporary.path()).unwrap(),
        cases: Vec::new(),
    };
    let sample = Sample::new();
    let bob = SigningKey::from_bytes(&[4; 32]);
    let new_account = SigningKey::from_bytes(&[5; 32]);
    let bob_key = hex::encode(bob.verifying_key().as_bytes());
    let config: Value =
        serde_json::from_slice(&fs::read(fixture_dir().join("profile-v2.json")).unwrap()).unwrap();
    let packet =
        |previous: &Block, transactions| seal(previous, transactions, AUTHORITY_A, &sample.a);
    let genesis = &sample.genesis;
    let new_registration = || Transaction::registration("Nuovo".into(), &new_account);
    let new_spend = || Transaction::new("Nuovo".into(), "Alice".into(), 1, 0, &new_account);

    for (name, transactions, expected) in invalid_replays(&sample) {
        corpus.case(
            name,
            &[genesis.clone(), packet(genesis, transactions)],
            &config,
        );
        assert_eq!(corpus.cases.last().unwrap().outcome, expected);
    }
    corpus.case("genesis", std::slice::from_ref(genesis), &config);
    corpus.case(
        "transfer",
        &[genesis.clone(), sample.transfer.clone()],
        &config,
    );
    corpus.case(
        "empty-payload",
        &[genesis.clone(), sample.empty_payload.clone()],
        &config,
    );
    let mut multi = vec![
        genesis.clone(),
        sample.transfer.clone(),
        sample.utf8_payload.clone(),
    ];
    let mut checkpoint = config.clone();
    checkpoint["tip"] = json!({"height": 2, "hash": sample.utf8_payload.hash});
    corpus.case("utf8-multiple-authorities", &multi, &checkpoint);
    multi.push(registration_block(&sample));
    corpus.case("registration", &multi, &config);

    let registration = packet(genesis, vec![new_registration()]);
    let mint_with_signature =
        Transaction::new("System".into(), "Nuovo".into(), 1, u64::MAX, &sample.a);
    let spend_registered = packet(&registration, vec![mint_with_signature, new_spend()]);
    corpus.case(
        "spend-after-registration",
        &[genesis.clone(), registration.clone(), spend_registered],
        &config,
    );
    corpus.case(
        "duplicate-across-blocks",
        &[
            genesis.clone(),
            sample.transfer.clone(),
            packet(&sample.transfer, sample.transfer.transactions.clone()),
        ],
        &config,
    );

    let oversized = Transaction::new_with_payload(
        "Alice".into(),
        "Bob".into(),
        1,
        0,
        Some("x".repeat(MAX_PAYLOAD_BYTES + 1)),
        &sample.alice,
    );
    let at_payload_limit = Transaction::new_with_payload(
        "Alice".into(),
        "Bob".into(),
        1,
        0,
        Some("è".repeat(MAX_PAYLOAD_BYTES / 2)),
        &sample.alice,
    );
    let uppercase_registration = Transaction::new_with_payload(
        "Nuovo".into(),
        "Registry".into(),
        0,
        0,
        Some(format!(
            "register:v1:{}",
            hex::encode_upper(new_account.verifying_key().as_bytes())
        )),
        &new_account,
    );
    let mut weak_key = [0; 32];
    weak_key[0] = 1;
    let mut weak_signature = [0; 64];
    weak_signature[0] = 1;
    let weak_registration = Transaction::signed_with_payload(
        "Nuovo".into(),
        "Registry".into(),
        0,
        0,
        Some(format!("register:v1:{}", hex::encode(weak_key))),
        Signature::from_bytes(&weak_signature),
    );
    assert!(weak_registration.verify(&VerifyingKey::from_bytes(&weak_key).unwrap()));

    // Alice's fixture seed signs this payment with zero signing nonce (R = identity).
    // It passes Dalek's ordinary verifier and fails its strict verifier.
    let signature = hex::decode(concat!(
        "0100000000000000000000000000000000000000000000000000000000000000",
        "46273ab7290606cdc2e3b11600d10581f7cb467c2df1f3efdcbaa740dce3e104",
    ))
    .unwrap();
    let mut ordinary_signature = sample.transfer.transactions[0].clone();
    ordinary_signature.signature = Some(Signature::from_slice(&signature).unwrap());
    assert!(ordinary_signature.verify(&sample.alice.verifying_key()));
    assert!(sample
        .alice
        .verifying_key()
        .verify_strict(
            &ordinary_signature.signing_payload(),
            ordinary_signature.signature.as_ref().unwrap(),
        )
        .is_err());

    for (name, transactions) in [
        (
            "register-and-spend-in-same-block",
            vec![new_registration(), new_spend()],
        ),
        (
            "register-and-credit-in-same-block",
            vec![new_registration(), mint("Nuovo", 1)],
        ),
        ("mint-to-unknown", vec![mint("Ignoto", 1)]),
        ("balance-overflow", vec![mint("Bob", u64::MAX)]),
        ("oversized-payload", vec![oversized.clone()]),
        ("payload-at-limit", vec![at_payload_limit]),
        ("misplaced-genesis-record", genesis.transactions.clone()),
        ("registration-uppercase-hex", vec![uppercase_registration]),
        (
            "registration-authority-name",
            vec![Transaction::registration(AUTHORITY_A.into(), &new_account)],
        ),
        ("registration-weak-key", vec![weak_registration]),
        ("spend-ordinary-signature", vec![ordinary_signature]),
        (
            "registration-repeated-name",
            vec![
                new_registration(),
                Transaction::registration("Nuovo".into(), &bob),
            ],
        ),
        (
            "registration-existing-name",
            vec![Transaction::registration("Alice".into(), &sample.alice)],
        ),
        (
            "self-transfer",
            vec![
                Transaction::new("Alice".into(), "Alice".into(), 100, 0, &sample.alice),
                Transaction::new("Alice".into(), "Bob".into(), 100, 1, &sample.alice),
            ],
        ),
        (
            "first-replay-error-before-oversized-payload",
            vec![mint("Ignoto", 1), oversized],
        ),
    ] {
        let blocks = [genesis.clone(), packet(genesis, transactions)];
        corpus.case(name, &blocks, &config);
    }

    let mut different_config = config.clone();
    different_config["accounts"][1]["amount"] = json!(101);
    corpus.case(
        "different-config-digest",
        std::slice::from_ref(genesis),
        &different_config,
    );

    let mut signed_genesis = genesis.clone();
    signed_genesis.seal(&sample.a);
    corpus.case("signed-genesis", &[signed_genesis], &config);

    for (name, initial_count, limit_at) in [
        ("initial-account-limit", ACCOUNT_LIMIT + 1, 0),
        ("registration-account-limit", ACCOUNT_LIMIT, 1),
    ] {
        let mut large = config.clone();
        large["accounts"] = json!((0..initial_count)
            .map(|i| json!({
                "name": format!("Account{i:05}"), "public_key": bob_key, "amount": 0
            }))
            .collect::<Vec<_>>());
        let (_, genesis) = replay_profile::convert(&serde_json::to_vec(&large).unwrap()).unwrap();
        let chain = Blockchain::new(genesis);
        let root = &chain.blocks()[0];
        let mut blocks = vec![root.clone()];
        if limit_at == 1 {
            blocks.push(packet(root, vec![new_registration()]));
        }
        corpus.add(name, &blocks, &large, Some(limit_at));
    }

    fs::write(
        directory.join("manifest.json"),
        serde_json::to_vec_pretty(&corpus.cases).unwrap(),
    )
    .unwrap();
}
