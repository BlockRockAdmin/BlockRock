//! Chain synchronisation between peers.
//!
//! The wire messages and the rules for applying them live here, away from the
//! swarm plumbing, so the interesting part can be tested without a network.

use blockrock_core::block::Block;
use blockrock_core::blockchain::{Blockchain, ChainError};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockAnnouncement {
    pub block: Block,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChainSnapshot {
    pub blocks: Vec<Block>,
}

// Un messaggio per blocco sigillato: la differenza di taglia fra le varianti
// non pesa, e un Box renderebbe solo piu' scomodo costruirle e confrontarle.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SyncRequest {
    /// "Send me your chain", asked of every peer we discover.
    GetChain,
    /// "I just sealed this", pushed to every connected peer.
    NewBlock(BlockAnnouncement),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SyncResponse {
    Chain(ChainSnapshot),
    Ack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockOutcome {
    /// Appended to our tip.
    Appended,
    /// We already hold this block.
    Known,
    /// It does not sit at our height: only the full chain can settle it.
    OutOfOrder,
}

pub fn snapshot_of(chain: &Blockchain) -> ChainSnapshot {
    ChainSnapshot {
        blocks: chain.get_blocks(),
    }
}

/// Applies a block announced by a peer. Blocks that do not extend our tip are
/// reported as [`BlockOutcome::OutOfOrder`] so the caller can ask for the
/// peer's whole chain instead of guessing.
pub fn apply_announcement(
    chain: &mut Blockchain,
    announcement: BlockAnnouncement,
) -> Result<BlockOutcome, ChainError> {
    let BlockAnnouncement { block } = announcement;
    let height = chain.blocks().len() as u32;

    if block.index < height {
        let known = chain
            .blocks()
            .get(block.index as usize)
            .map(|ours| ours.hash == block.hash)
            .unwrap_or(false);
        return Ok(if known {
            BlockOutcome::Known
        } else {
            BlockOutcome::OutOfOrder
        });
    }
    if block.index > height {
        return Ok(BlockOutcome::OutOfOrder);
    }

    chain.try_append_block(block)?;
    Ok(BlockOutcome::Appended)
}

/// Adopts a peer's chain when it is longer and valid. Returns whether the
/// local chain was replaced.
pub fn apply_snapshot(chain: &mut Blockchain, snapshot: ChainSnapshot) -> Result<bool, ChainError> {
    chain.try_adopt_chain(snapshot.blocks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use blockrock_core::genesis::GenesisConfig;
    use blockrock_core::transaction::Transaction;
    use ed25519_dalek::SigningKey;
    use rand::rngs::OsRng;
    use std::collections::HashMap;

    struct Network {
        authority: SigningKey,
        alice: SigningKey,
    }

    impl Network {
        fn new() -> Self {
            Network {
                authority: SigningKey::generate(&mut OsRng),
                alice: SigningKey::generate(&mut OsRng),
            }
        }

        fn node(&self) -> Blockchain {
            Blockchain::new(
                GenesisConfig::new(
                    "blockrock".into(),
                    HashMap::from([("blockrock".into(), self.authority.verifying_key())]),
                    HashMap::from([
                        ("Alice".into(), (self.alice.verifying_key(), 100)),
                        ("Bob".into(), (self.alice.verifying_key(), 50)),
                    ]),
                )
                .unwrap(),
            )
        }

        fn seal_transfer(&self, chain: &mut Blockchain, amount: u64, nonce: u64) {
            let tx = Transaction::new(
                "Alice".to_string(),
                "Bob".to_string(),
                amount,
                nonce,
                &self.alice,
            );
            chain
                .add_block(vec![tx], "blockrock", &self.authority)
                .unwrap();
        }
    }

    #[test]
    fn an_announced_block_uses_the_genesis_sender_key() {
        let network = Network::new();
        let mut author = network.node();
        network.seal_transfer(&mut author, 20, 0);

        let mut receiver = network.node();
        let announcement = BlockAnnouncement {
            block: author.blocks()[1].clone(),
        };

        assert_eq!(
            apply_announcement(&mut receiver, announcement).unwrap(),
            BlockOutcome::Appended
        );
        assert_eq!(receiver.balance_of("Alice"), 80);
        assert!(receiver.public_key("Alice").is_some());
        assert!(receiver.validate_chain());
    }

    #[test]
    fn a_block_already_held_is_not_applied_twice() {
        let network = Network::new();
        let mut author = network.node();
        network.seal_transfer(&mut author, 20, 0);

        let mut receiver = network.node();
        let announcement = BlockAnnouncement {
            block: author.blocks()[1].clone(),
        };
        apply_announcement(&mut receiver, announcement.clone()).unwrap();

        assert_eq!(
            apply_announcement(&mut receiver, announcement).unwrap(),
            BlockOutcome::Known
        );
        assert_eq!(receiver.blocks().len(), 2);
        assert_eq!(receiver.balance_of("Alice"), 80);
    }

    #[test]
    fn a_block_from_the_future_asks_for_the_whole_chain() {
        let network = Network::new();
        let mut author = network.node();
        network.seal_transfer(&mut author, 10, 0);
        network.seal_transfer(&mut author, 10, 1);

        let mut receiver = network.node();
        let announcement = BlockAnnouncement {
            block: author.blocks()[2].clone(),
        };

        assert_eq!(
            apply_announcement(&mut receiver, announcement).unwrap(),
            BlockOutcome::OutOfOrder
        );
        assert_eq!(receiver.blocks().len(), 1);

        // Which is exactly what the snapshot settles.
        assert!(apply_snapshot(&mut receiver, snapshot_of(&author)).unwrap());
        assert_eq!(receiver.blocks().len(), 3);
        assert_eq!(receiver.balance_of("Alice"), 80);
    }

    #[test]
    fn a_shorter_snapshot_never_rewinds_us() {
        let network = Network::new();
        let mut author = network.node();
        network.seal_transfer(&mut author, 10, 0);

        let behind = network.node();
        assert!(!apply_snapshot(&mut author, snapshot_of(&behind)).unwrap());
        assert_eq!(author.blocks().len(), 2);
    }

    #[test]
    fn a_block_sealed_by_an_untrusted_key_is_rejected() {
        let network = Network::new();
        let other = Network::new();
        let mut receiver = network.node();
        let block = Block::sealed(
            1,
            vec![],
            receiver.blocks()[0].hash.clone(),
            "blockrock".into(),
            &other.authority,
        );

        assert_eq!(
            apply_announcement(&mut receiver, BlockAnnouncement { block }),
            Err(ChainError::InvalidSeal(1))
        );
        assert_eq!(receiver.blocks().len(), 1);
    }

    #[test]
    fn both_configured_authorities_can_seal_after_sync() {
        let alice = SigningKey::generate(&mut OsRng);
        let bob = SigningKey::generate(&mut OsRng);
        let genesis = GenesisConfig::new(
            "Alice".into(),
            HashMap::from([
                ("Alice".into(), alice.verifying_key()),
                ("Bob".into(), bob.verifying_key()),
            ]),
            HashMap::new(),
        )
        .unwrap();
        let mut author = Blockchain::new(genesis.clone());
        author.add_block(Vec::new(), "Alice", &alice).unwrap();
        let mut follower = Blockchain::new(genesis);
        assert!(apply_snapshot(&mut follower, snapshot_of(&author)).unwrap());
        follower.add_block(Vec::new(), "Bob", &bob).unwrap();
        assert!(follower.validate_chain());
    }
}
