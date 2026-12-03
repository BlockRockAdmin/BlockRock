use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use blake2::{Blake2b512, Digest};
use blockrock_core::audit::{self, AuditError, ErrorCode, TrustedProfile};
use blockrock_core::block::Block;
use blockrock_core::blockchain::{Blockchain, ChainError, GenesisConfig};
use blockrock_core::transaction::Transaction;
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const HEADER_BYTES: usize = 10;
const BLOCK_FIELDS_BEFORE_TRANSACTIONS: usize = 16;
const AUTHORITY_A: &str = "validator-a";
const AUTHORITY_B: &str = "validator-b";
const PAYLOAD: &str = "temperatura: 21 °C 🌡";

struct Sample {
    a: SigningKey,
    b: SigningKey,
    alice: SigningKey,
    genesis: Block,
    transfer: Block,
    empty_payload: Block,
    utf8_payload: Block,
}

impl Sample {
    fn new() -> Self {
        let a = SigningKey::from_bytes(&[1; 32]);
        let b = SigningKey::from_bytes(&[2; 32]);
        let alice = SigningKey::from_bytes(&[3; 32]);
        let genesis = Self::chain(&a, &b, &alice).get_blocks().remove(0);
        let transfer = seal(
            &genesis,
            vec![Transaction::new("Alice".into(), "Bob".into(), 7, 0, &alice)],
            AUTHORITY_A,
            &a,
        );
        let empty_payload = seal(
            &genesis,
            vec![Transaction::new_with_payload(
                "Alice".into(),
                "Bob".into(),
                7,
                0,
                Some(String::new()),
                &alice,
            )],
            AUTHORITY_A,
            &a,
        );
        let utf8_payload = seal(
            &transfer,
            vec![
                Transaction::new_with_payload(
                    "Alice".into(),
                    "Bob".into(),
                    9,
                    1,
                    Some(PAYLOAD.into()),
                    &alice,
                ),
                Transaction::unsigned("System".into(), "Bob".into(), 1, 0),
            ],
            AUTHORITY_B,
            &b,
        );
        Self {
            a,
            b,
            alice,
            genesis,
            transfer,
            empty_payload,
            utf8_payload,
        }
    }

    fn ledger(&self) -> Blockchain {
        Self::chain(&self.a, &self.b, &self.alice)
    }

    fn chain(a: &SigningKey, b: &SigningKey, alice: &SigningKey) -> Blockchain {
        let bob = SigningKey::from_bytes(&[4; 32]);
        Blockchain::new(
            GenesisConfig::new(
                AUTHORITY_A.into(),
                HashMap::from([
                    (AUTHORITY_A.into(), a.verifying_key()),
                    (AUTHORITY_B.into(), b.verifying_key()),
                ]),
                HashMap::from([
                    ("Alice".into(), (alice.verifying_key(), 100)),
                    ("Bob".into(), (bob.verifying_key(), 50)),
                ]),
            )
            .unwrap(),
        )
    }

    fn profile(&self) -> Value {
        json!({
            "genesis_hash": self.genesis.hash,
            "authorities": [authority(AUTHORITY_A, &self.a), authority(AUTHORITY_B, &self.b)]
        })
    }
}

fn seal(previous: &Block, transactions: Vec<Transaction>, name: &str, key: &SigningKey) -> Block {
    let index = previous.index + 1;
    let mut block = Block::with_timestamp(
        index,
        transactions,
        previous.hash.clone(),
        name.into(),
        1_700_000_000 + u64::from(index),
    );
    block.seal(key);
    block
}

fn authority(name: &str, key: &SigningKey) -> Value {
    json!({"name": name, "public_key": hex::encode(key.verifying_key().to_bytes())})
}

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/audit")
}

#[derive(Serialize)]
struct Case {
    name: String,
    brau: String,
    profile: String,
    outcome: &'static str,
    block_index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pad_to_bytes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replay_error: Option<&'static str>,
}

struct Corpus {
    directory: PathBuf,
    update: bool,
    cases: Vec<Case>,
}

impl Corpus {
    fn new() -> Self {
        Self {
            directory: fixture_dir(),
            update: std::env::var("UPDATE_AUDIT_FIXTURES").as_deref() == Ok("1"),
            cases: Vec::new(),
        }
    }

    fn file(&self, name: &str, expected: &[u8]) {
        let path = self.directory.join(name);
        if self.update {
            fs::write(&path, expected).unwrap();
        }
        let stored = fs::read(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(stored == expected, "{name}: fixture bytes differ");
    }

    fn json(&self, name: &str, value: &impl Serialize) {
        let mut bytes = serde_json::to_vec_pretty(value).unwrap();
        bytes.push(b'\n');
        self.file(name, &bytes);
    }

    fn case(&mut self, case: Case) {
        let mut bytes = fs::read(self.directory.join(&case.brau)).unwrap();
        if let Some(size) = case.pad_to_bytes {
            assert!(bytes.len() < size);
            bytes.resize(size, 0);
        }
        let profile_bytes = fs::read(self.directory.join(&case.profile)).unwrap();
        let profile = TrustedProfile::from_json(&profile_bytes).unwrap();
        let actual = match audit::verify(&bytes, &profile) {
            Ok(()) => ("ok", None),
            Err(error) => (error.code.as_str(), error.block_index),
        };
        assert_eq!(actual, (case.outcome, case.block_index), "{}", case.name);
        self.cases.push(case);
    }

    fn valid(
        &mut self,
        name: &str,
        blocks: &[Block],
        profile_file: &str,
        replay_error: Option<&'static str>,
    ) -> Vec<u8> {
        let profile =
            TrustedProfile::from_json(&fs::read(self.directory.join(profile_file)).unwrap())
                .unwrap();
        let bytes = audit::export(blocks, &profile).unwrap();
        assert_eq!(audit::export(blocks, &profile).unwrap(), bytes, "{name}");
        let brau = format!("{name}.brau");
        self.file(&brau, &bytes);
        self.case(Case {
            name: name.into(),
            brau,
            profile: profile_file.into(),
            outcome: "ok",
            block_index: None,
            pad_to_bytes: None,
            replay_error,
        });
        bytes
    }

    fn reject(&mut self, name: &str, bytes: &[u8], outcome: &'static str, index: Option<u32>) {
        let brau = format!("{name}.brau");
        self.file(&brau, bytes);
        self.reject_with(name, &brau, "profile.json", outcome, index);
    }

    fn reject_with(
        &mut self,
        name: &str,
        brau: &str,
        profile: &str,
        outcome: &'static str,
        index: Option<u32>,
    ) {
        self.case(Case {
            name: name.into(),
            brau: brau.into(),
            profile: profile.into(),
            outcome,
            block_index: index,
            pad_to_bytes: None,
            replay_error: None,
        });
    }
}

fn patch(bytes: &[u8], offset: usize, replacement: &[u8]) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    bytes[offset..offset + replacement.len()].copy_from_slice(replacement);
    bytes
}

fn replace(bytes: &[u8], original: &[u8], replacement: &[u8]) -> Vec<u8> {
    assert_eq!(original.len(), replacement.len());
    let mut matches = bytes
        .windows(original.len())
        .enumerate()
        .filter_map(|(offset, window)| (window == original).then_some(offset));
    let offset = matches.next().expect("field not found");
    assert_eq!(matches.next(), None, "ambiguous fixture mutation");
    patch(bytes, offset, replacement)
}

#[test]
fn audit_vectors() {
    let sample = Sample::new();
    let mut corpus = Corpus::new();
    let profile = sample.profile();
    corpus.json("profile.json", &profile);
    let mut checkpoint = profile.clone();
    checkpoint["tip"] = json!({"height": 2, "hash": sample.utf8_payload.hash});
    corpus.json("profile-tip.json", &checkpoint);

    let genesis = corpus.valid(
        "genesis",
        std::slice::from_ref(&sample.genesis),
        "profile.json",
        None,
    );
    let transfer = corpus.valid(
        "transfer",
        &[sample.genesis.clone(), sample.transfer.clone()],
        "profile.json",
        None,
    );
    corpus.valid(
        "empty-payload",
        &[sample.genesis.clone(), sample.empty_payload.clone()],
        "profile.json",
        None,
    );
    let blocks = vec![
        sample.genesis.clone(),
        sample.transfer.clone(),
        sample.utf8_payload.clone(),
    ];
    let mut chain = sample.ledger();
    for block in &blocks[1..] {
        chain.try_append_block(block.clone()).unwrap();
    }
    chain.validate().unwrap();
    corpus.json(
        "chain.json",
        &json!({"version": 1, "blocks": chain.blocks()}),
    );
    let multi = corpus.valid(
        "utf8-multiple-authorities",
        &blocks,
        "profile-tip.json",
        None,
    );

    let registration = registration_block(&sample);
    chain.try_append_block(registration.clone()).unwrap();
    assert!(chain.public_key("Nuovo").is_some());
    let mut registered = blocks.clone();
    registered.push(registration);
    corpus.valid("registration", &registered, "profile.json", None);

    let legacy = Block::with_timestamp(0, vec![], "0".into(), AUTHORITY_A.into(), 0);
    let mut legacy_profile = profile.clone();
    legacy_profile["genesis_hash"] = json!(legacy.hash);
    corpus.json("profile-legacy.json", &legacy_profile);
    let legacy_transfer = seal(
        &legacy,
        sample.transfer.transactions.clone(),
        AUTHORITY_A,
        &sample.a,
    );
    corpus.valid(
        "legacy-transfer",
        &[legacy, legacy_transfer],
        "profile-legacy.json",
        None,
    );

    let block_one = genesis.len();
    let block_two = transfer.len();
    let wrong_index = patch(&multi, block_one + 4, &99_u32.to_le_bytes());
    corpus.reject("wrong-index", &wrong_index, "index", Some(1));
    let wrong_link = replace(
        &multi[block_two..],
        sample.transfer.hash.as_bytes(),
        &[b'0'; 64],
    );
    let mut broken_chain = multi[..block_two].to_vec();
    broken_chain.extend(wrong_link);
    corpus.reject("wrong-link", &broken_chain, "link", Some(2));
    corpus.reject(
        "wrong-hash",
        &replace(&multi, sample.utf8_payload.hash.as_bytes(), &[b'0'; 64]),
        "hash",
        Some(2),
    );
    corpus.reject(
        "wrong-seal",
        &patch(&multi, multi.len() - 1, &[multi[multi.len() - 1] ^ 1]),
        "seal",
        Some(2),
    );
    let mut missing_seal = multi[..multi.len() - 64].to_vec();
    let length = u32::try_from(missing_seal.len() - block_two - 4).unwrap();
    missing_seal[block_two..block_two + 4].copy_from_slice(&length.to_le_bytes());
    *missing_seal.last_mut().unwrap() = 0;
    corpus.reject("missing-seal", &missing_seal, "missing_seal", Some(2));

    let mut wrong_key = profile.clone();
    wrong_key["authorities"][1] = authority(AUTHORITY_B, &sample.a);
    corpus.json("profile-wrong-key.json", &wrong_key);
    corpus.reject_with(
        "wrong-key",
        "utf8-multiple-authorities.brau",
        "profile-wrong-key.json",
        "seal",
        Some(2),
    );
    let mut unknown = profile.clone();
    unknown["authorities"] = json!([authority(AUTHORITY_A, &sample.a)]);
    corpus.json("profile-unknown-authority.json", &unknown);
    corpus.reject_with(
        "unknown-authority",
        "utf8-multiple-authorities.brau",
        "profile-unknown-authority.json",
        "authority",
        Some(2),
    );

    let mut wrong_id = sample.utf8_payload.clone();
    let id_original = std::mem::replace(&mut wrong_id.transactions[0].id, "0".repeat(64));
    wrong_id.hash = wrong_id.calculate_hash();
    wrong_id.seal(&sample.b);
    let bytes = replace(
        &multi,
        id_original.as_bytes(),
        wrong_id.transactions[0].id.as_bytes(),
    );
    let bytes = replace(
        &bytes,
        sample.utf8_payload.hash.as_bytes(),
        wrong_id.hash.as_bytes(),
    );
    let bytes = replace(
        &bytes,
        &sample.utf8_payload.authority_signature.unwrap().to_bytes(),
        &wrong_id.authority_signature.unwrap().to_bytes(),
    );
    corpus.reject(
        "wrong-id-with-valid-seal",
        &bytes,
        "transaction_id",
        Some(2),
    );
    let mut payload = PAYLOAD.as_bytes().to_vec();
    payload[0] = b'T';
    corpus.reject(
        "wrong-payload",
        &replace(&multi, PAYLOAD.as_bytes(), &payload),
        "transaction_id",
        Some(2),
    );
    payload[0] = 0xff;
    corpus.reject(
        "invalid-utf8",
        &replace(&multi, PAYLOAD.as_bytes(), &payload),
        "utf8",
        Some(2),
    );
    corpus.reject(
        "invalid-option-tag",
        &patch(&genesis, genesis.len() - 1, &[2]),
        "option_tag",
        Some(0),
    );

    framing_cases(&mut corpus, &genesis, &multi, &wrong_index, block_two);
    checkpoint_cases(&mut corpus, profile, checkpoint);
    replay_cases(&mut corpus, &sample);

    corpus.json("manifest.json", &corpus.cases);
    println!(
        "BRAU v1: {} accepted, {} rejected",
        corpus
            .cases
            .iter()
            .filter(|case| case.outcome == "ok")
            .count(),
        corpus
            .cases
            .iter()
            .filter(|case| case.outcome != "ok")
            .count(),
    );
}

fn framing_cases(
    corpus: &mut Corpus,
    genesis: &[u8],
    multi: &[u8],
    wrong_index: &[u8],
    block_two: usize,
) {
    corpus.reject("empty-input", &[], "empty_input", None);
    corpus.reject("wrong-magic", &patch(genesis, 0, b"BRAX"), "magic", None);
    corpus.reject(
        "wrong-version",
        &patch(genesis, 4, &2_u16.to_le_bytes()),
        "version",
        None,
    );
    corpus.reject("truncated-header", &genesis[..9], "truncated", None);
    corpus.reject(
        "truncated-block",
        &multi[..multi.len() - 1],
        "truncated",
        Some(2),
    );
    corpus.reject(
        "first-error-before-truncation",
        &wrong_index[..block_two + 1],
        "index",
        Some(1),
    );
    corpus.reject(
        "empty-chain",
        &patch(&genesis[..HEADER_BYTES], 6, &0_u32.to_le_bytes()),
        "empty_chain",
        None,
    );

    let mut trailing = genesis.to_vec();
    trailing.push(0);
    corpus.reject("trailing-bytes", &trailing, "trailing_bytes", None);
    let length = u32::try_from(trailing.len() - HEADER_BYTES - 4).unwrap();
    corpus.reject(
        "record-trailing",
        &patch(&trailing, HEADER_BYTES, &length.to_le_bytes()),
        "record_trailing",
        Some(0),
    );
    corpus.reject(
        "too-many-blocks",
        &patch(genesis, 6, &(audit::MAX_BLOCKS + 1).to_le_bytes()),
        "block_limit",
        None,
    );
    corpus.reject(
        "block-count-at-limit",
        &patch(genesis, 6, &audit::MAX_BLOCKS.to_le_bytes()),
        "truncated",
        Some(1),
    );
    corpus.reject(
        "oversized-record",
        &patch(genesis, HEADER_BYTES, &u32::MAX.to_le_bytes()),
        "length_limit",
        Some(0),
    );
    let authority = HEADER_BYTES + 4 + BLOCK_FIELDS_BEFORE_TRANSACTIONS;
    corpus.reject(
        "oversized-string",
        &patch(genesis, authority, &u32::MAX.to_le_bytes()),
        "length_limit",
        Some(0),
    );
    corpus.reject(
        "short-string",
        &patch(genesis, authority, &1000_u32.to_le_bytes()),
        "truncated",
        Some(0),
    );
    let counter = authority - 4;
    let header_only = patch(
        &genesis[..authority],
        HEADER_BYTES,
        &(BLOCK_FIELDS_BEFORE_TRANSACTIONS as u32).to_le_bytes(),
    );
    corpus.reject(
        "impossible-transaction-count",
        &patch(&header_only, counter, &u32::MAX.to_le_bytes()),
        "truncated",
        Some(0),
    );
    for (name, size, outcome) in [
        (
            "export-size-at-limit",
            audit::MAX_EXPORT_BYTES,
            "trailing_bytes",
        ),
        (
            "export-size-over-limit",
            audit::MAX_EXPORT_BYTES + 1,
            "export_limit",
        ),
    ] {
        corpus.case(Case {
            name: name.into(),
            brau: "genesis.brau".into(),
            profile: "profile.json".into(),
            outcome,
            block_index: None,
            pad_to_bytes: Some(size),
            replay_error: None,
        });
    }
}

fn checkpoint_cases(corpus: &mut Corpus, mut profile: Value, mut checkpoint: Value) {
    profile["genesis_hash"] = json!("0".repeat(64));
    corpus.json("profile-wrong-genesis.json", &profile);
    corpus.reject_with(
        "wrong-genesis",
        "genesis.brau",
        "profile-wrong-genesis.json",
        "genesis",
        Some(0),
    );
    corpus.reject_with(
        "wrong-tip-height",
        "transfer.brau",
        "profile-tip.json",
        "tip_height",
        None,
    );
    checkpoint["tip"]["hash"] = json!("0".repeat(64));
    corpus.json("profile-wrong-tip-hash.json", &checkpoint);
    corpus.reject_with(
        "wrong-tip-hash",
        "utf8-multiple-authorities.brau",
        "profile-wrong-tip-hash.json",
        "tip_hash",
        None,
    );
}

fn replay_cases(corpus: &mut Corpus, sample: &Sample) {
    let tx = &sample.transfer.transactions[0];
    let mut wrong_signature = tx.clone();
    wrong_signature.signature = sample.empty_payload.transactions[0].signature;
    let wrong_nonce = Transaction::new("Alice".into(), "Bob".into(), 7, 1, &sample.alice);
    let too_much = Transaction::new("Alice".into(), "Bob".into(), 101, 0, &sample.alice);
    let cases = [
        (
            "replay-wrong-signature",
            vec![wrong_signature],
            "invalid_signature",
        ),
        ("replay-wrong-nonce", vec![wrong_nonce], "invalid_nonce"),
        (
            "replay-duplicate",
            vec![tx.clone(), tx.clone()],
            "duplicate_transaction",
        ),
        (
            "replay-insufficient-funds",
            vec![too_much],
            "insufficient_funds",
        ),
    ];

    for (name, transactions, expected) in cases {
        let block = seal(&sample.genesis, transactions, AUTHORITY_A, &sample.a);
        let mut ledger = sample.ledger();
        let blocks = [sample.genesis.clone(), block];
        let replay_error = ledger.try_adopt_chain(blocks.to_vec()).unwrap_err();
        let actual = match replay_error {
            ChainError::InvalidSignature(_) => "invalid_signature",
            ChainError::InvalidNonce { .. } => "invalid_nonce",
            ChainError::DuplicateTransaction(_) => "duplicate_transaction",
            ChainError::InsufficientFunds { .. } => "insufficient_funds",
            other => panic!("unexpected replay error: {other:?}"),
        };
        assert_eq!(actual, expected, "{name}");
        corpus.valid(name, &blocks, "profile.json", Some(expected));
    }
}

fn registration_block(sample: &Sample) -> Block {
    seal(
        &sample.utf8_payload,
        vec![Transaction::registration(
            "Nuovo".into(),
            &SigningKey::from_bytes(&[5; 32]),
        )],
        AUTHORITY_A,
        &sample.a,
    )
}

#[derive(Deserialize)]
struct ConsensusBlock {
    vector: String,
    index: usize,
    block_preimage_hex: String,
    hash: String,
    seal_message_hex: String,
    seal_hex: Option<String>,
    transactions: Vec<ConsensusTransaction>,
}

#[derive(Deserialize)]
struct ConsensusTransaction {
    signing_payload_hex: String,
    id: String,
    signature_hex: Option<String>,
}

#[test]
fn consensus_bytes() {
    let golden: Vec<ConsensusBlock> =
        serde_json::from_slice(&fs::read(fixture_dir().join("consensus.json")).unwrap()).unwrap();
    let sample = Sample::new();
    let registration = registration_block(&sample);
    let blocks = [
        ("genesis", &sample.genesis),
        ("transfer", &sample.transfer),
        ("empty-payload", &sample.empty_payload),
        ("utf8-multiple-authorities", &sample.utf8_payload),
        ("registration", &registration),
    ];
    assert_eq!(golden.len(), blocks.len());
    for (expected, (name, block)) in golden.iter().zip(blocks) {
        assert_eq!(expected.vector, name);
        assert_eq!(expected.index, block.index as usize, "{name}");
        let preimage = hex::decode(&expected.block_preimage_hex).unwrap();
        assert_eq!(
            hex::encode(&Blake2b512::digest(preimage)[..32]),
            expected.hash,
            "{name}"
        );
        assert_eq!(block.calculate_hash(), expected.hash, "{name}");
        assert_eq!(
            hex::encode(block.signing_payload()),
            expected.seal_message_hex,
            "{name}"
        );
        assert_eq!(
            block
                .authority_signature
                .map(|sig| hex::encode(sig.to_bytes())),
            expected.seal_hex,
            "{name}"
        );

        assert_eq!(
            block.transactions.len(),
            expected.transactions.len(),
            "{name}"
        );
        for (tx, expected) in block.transactions.iter().zip(&expected.transactions) {
            assert_eq!(
                hex::encode(tx.signing_payload()),
                expected.signing_payload_hex,
                "{name}"
            );
            assert_eq!(tx.id, expected.id, "{name}");
            assert_eq!(
                tx.signature.map(|sig| hex::encode(sig.to_bytes())),
                expected.signature_hex,
                "{name}"
            );
        }
    }
}

#[test]
fn exporter_enforces_limits_and_trusted_profile() {
    let sample = Sample::new();
    let trusted =
        TrustedProfile::from_json(&serde_json::to_vec(&sample.profile()).unwrap()).unwrap();
    let error = |code, block_index| Err(AuditError { code, block_index });
    assert_eq!(
        audit::export(&[], &trusted),
        error(ErrorCode::EmptyChain, None)
    );
    let excess = vec![sample.genesis.clone(); audit::MAX_BLOCKS as usize + 1];
    assert_eq!(
        audit::export(&excess, &trusted),
        error(ErrorCode::BlockLimit, None)
    );
    let mut block = sample.transfer.clone();
    block.transactions[0].payload = Some("x".repeat(audit::MAX_EXPORT_BYTES));
    assert_eq!(
        audit::export(&[sample.genesis.clone(), block], &trusted),
        error(ErrorCode::ExportLimit, None)
    );

    let mut untrusted = sample.profile();
    untrusted["genesis_hash"] = json!("0".repeat(64));
    let wrong_genesis =
        TrustedProfile::from_json(&serde_json::to_vec(&untrusted).unwrap()).unwrap();
    assert_eq!(
        audit::export(&[sample.genesis], &wrong_genesis),
        error(ErrorCode::Genesis, Some(0))
    );

    untrusted["authorities"][1] = untrusted["authorities"][0].clone();
    assert!(TrustedProfile::from_json(&serde_json::to_vec(&untrusted).unwrap()).is_err());
    untrusted["authorities"][1] = authority(AUTHORITY_B, &sample.b);
    untrusted["authorities"][1]["public_key"] = json!("00");
    assert!(TrustedProfile::from_json(&serde_json::to_vec(&untrusted).unwrap()).is_err());
}
