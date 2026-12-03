use super::blockchain::ChainError;
use super::transaction::{Amount, Transaction};
use std::collections::HashMap;

/// A pool of validated transactions waiting to be sealed into a block.
///
/// The mempool is **not** persisted: on restart pending transactions are lost,
/// which is the expected behaviour for a best-effort submission layer.
/// Byte di transazioni oltre i quali conviene sigillare subito invece di
/// aspettare il prossimo tick. Con transazioni ordinarie sono qualche centinaio
/// di elementi per blocco.
pub const SEAL_THRESHOLD_BYTES: usize = 64 * 1024;

/// Quanti byte il mempool accetta di tenere in attesa. Finche' ogni transazione
/// veniva sigillata all'istante il pool non cresceva mai; ora che si accumula,
/// senza questo tetto sarebbe memoria illimitata offerta a chiunque sappia
/// firmare.
pub const MAX_MEMPOOL_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct Mempool {
    /// Transactions indexed by their id so duplicates are rejected in O(1).
    pending: HashMap<String, Transaction>,
    /// Somma dei pesi di `pending`, tenuta aggiornata per non doverla
    /// ricalcolare a ogni invio.
    bytes: usize,
}

impl Mempool {
    pub fn new() -> Self {
        Self {
            pending: HashMap::new(),
            bytes: 0,
        }
    }

    /// Byte di transazioni attualmente in attesa.
    pub fn weight(&self) -> usize {
        self.bytes
    }

    /// `true` quando il lotto e' abbastanza pieno da valere un blocco subito,
    /// senza aspettare il tick.
    pub fn is_worth_sealing(&self) -> bool {
        self.bytes >= SEAL_THRESHOLD_BYTES
    }

    /// Number of transactions currently waiting.
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Adds a transaction after the chain checks its form, signature and accounts.
    /// The pool also checks duplicates, pending nonces, funds and its byte budget.
    pub(crate) fn queue(
        &mut self,
        transaction: Transaction,
        balances: &HashMap<String, Amount>,
        nonces: &HashMap<String, u64>,
        tx_exists_on_chain: bool,
    ) -> Result<String, ChainError> {
        if tx_exists_on_chain || self.pending.contains_key(&transaction.id) {
            return Err(ChainError::DuplicateTransaction(transaction.id));
        }

        if transaction.is_registration() {
            if self
                .pending
                .values()
                .any(|tx| tx.sender == transaction.sender)
            {
                return Err(ChainError::AccountAlreadyRegistered(transaction.sender));
            }
        } else {
            // Nonces follow the sender’s sequence, including the pending prefix.
            let queued_from_sender = self
                .pending
                .values()
                .filter(|pending| pending.sender == transaction.sender)
                .count() as u64;
            let expected_nonce = nonces
                .get(&transaction.sender)
                .copied()
                .unwrap_or(0)
                .checked_add(queued_from_sender)
                .filter(|nonce| *nonce < u64::MAX)
                .ok_or_else(|| ChainError::NonceOverflow(transaction.sender.clone()))?;
            if transaction.nonce != expected_nonce {
                return Err(ChainError::InvalidNonce {
                    sender: transaction.sender.clone(),
                    expected: expected_nonce,
                    found: transaction.nonce,
                });
            }

            // Reserve funds for the sender's pending transactions.
            let already_spent: u64 = self
                .pending
                .values()
                .filter(|tx| tx.sender == transaction.sender)
                .map(|tx| tx.amount)
                .sum();
            let on_chain_balance = balances.get(&transaction.sender).copied().unwrap_or(0);
            let available = on_chain_balance.saturating_sub(already_spent);
            if available < transaction.amount {
                return Err(ChainError::InsufficientFunds {
                    sender: transaction.sender.clone(),
                    balance: available,
                    amount: transaction.amount,
                });
            }

            // Reserve room for incoming credits against the committed balance.
            // A transfer to oneself cannot increase the balance.
            if transaction.sender != transaction.receiver {
                let credits = self
                    .pending
                    .values()
                    .filter(|tx| tx.receiver == transaction.receiver && tx.sender != tx.receiver)
                    .try_fold(transaction.amount, |total, tx| total.checked_add(tx.amount));
                credits
                    .and_then(|total| total.checked_add(balances[&transaction.receiver]))
                    .ok_or_else(|| ChainError::BalanceOverflow(transaction.receiver.clone()))?;
            }
        }

        // Report backpressure only after validating the transaction.
        let weight = transaction.weight();
        if self.bytes + weight > MAX_MEMPOOL_BYTES {
            return Err(ChainError::MempoolFull {
                queued: self.bytes,
                max: MAX_MEMPOOL_BYTES,
            });
        }

        let id = transaction.id.clone();
        self.pending.insert(id.clone(), transaction);
        self.bytes += weight;
        Ok(id)
    }

    /// Removes and returns all pending transactions, sorted by nonce within
    /// each sender so that they can be applied in order.
    pub fn drain(&mut self) -> Vec<Transaction> {
        let mut transactions: Vec<Transaction> = self.pending.drain().map(|(_, tx)| tx).collect();
        // Il peso segue il contenuto: dimenticarlo qui farebbe credere al pool
        // di essere pieno per sempre.
        self.bytes = 0;
        // Sort by (sender, nonce) so that transactions from the same sender
        // are applied in the correct order within a block.
        transactions.sort_by(|a, b| a.sender.cmp(&b.sender).then_with(|| a.nonce.cmp(&b.nonce)));
        transactions
    }

    /// Returns a reference to the pending transactions (for inspection).
    pub fn pending_transactions(&self) -> impl Iterator<Item = &Transaction> {
        self.pending.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blockchain::{Blockchain, GenesisConfig};
    use crate::transaction::Transaction;
    use ed25519_dalek::SigningKey;
    use rand::rngs::OsRng;

    fn alice_key() -> SigningKey {
        SigningKey::generate(&mut OsRng)
    }

    fn chain(key: &SigningKey) -> Blockchain {
        let public = key.verifying_key();
        Blockchain::new(
            GenesisConfig::new(
                "test".into(),
                HashMap::from([("test".into(), public)]),
                HashMap::from([
                    ("Alice".into(), (public, 100)),
                    ("Bob".into(), (public, 50)),
                    ("Charlie".into(), (public, 30)),
                ]),
            )
            .unwrap(),
        )
    }

    #[test]
    fn queue_valid_transaction() {
        let key = alice_key();
        let mut chain = chain(&key);

        let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 30, 0, &key);
        let id = chain.queue_transaction(tx).unwrap();
        assert_eq!(chain.pending_count(), 1);
        assert_eq!(chain.pending_transactions().next().unwrap().id, id);
    }

    #[test]
    fn reject_duplicate_in_pool() {
        let key = alice_key();
        let mut chain = chain(&key);

        let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 30, 0, &key);
        chain.queue_transaction(tx.clone()).unwrap();
        let result = chain.queue_transaction(tx);
        assert!(result.is_err());
    }

    #[test]
    fn reject_insufficient_funds() {
        let key = alice_key();
        let mut chain = chain(&key);
        // Alice starts with 100, try to send 200
        let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 200, 0, &key);
        let result = chain.queue_transaction(tx);
        assert!(result.is_err());
    }

    #[test]
    fn reject_wrong_nonce() {
        let key = alice_key();
        let mut chain = chain(&key);
        // Nonce should be 0, but we send 5
        let tx = Transaction::new("Alice".to_string(), "Bob".to_string(), 10, 5, &key);
        let result = chain.queue_transaction(tx);
        assert!(result.is_err());
    }

    #[test]
    fn drain_returns_sorted() {
        let key = alice_key();
        let mut chain = chain(&key);

        let tx1 = Transaction::new("Bob".to_string(), "Charlie".to_string(), 10, 0, &key);
        let tx2 = Transaction::new("Alice".to_string(), "Charlie".to_string(), 20, 0, &key);

        chain.queue_transaction(tx1).unwrap();
        chain.queue_transaction(tx2).unwrap();

        chain.seal_mempool("test", &key).unwrap();
        let drained = &chain.blocks()[1].transactions;
        assert_eq!(chain.pending_count(), 0);
        // Alice < Bob alphabetically, so Alice's tx should come first
        assert_eq!(drained[0].sender, "Alice");
        assert_eq!(drained[1].sender, "Bob");
    }

    #[test]
    fn queue_considers_already_spent() {
        let key = alice_key();
        let mut chain = chain(&key);
        // Alice has 100. Queue 60, then try to queue another 60 → should fail.
        let tx1 = Transaction::new("Alice".to_string(), "Bob".to_string(), 60, 0, &key);
        let tx2 = Transaction::new("Alice".to_string(), "Charlie".to_string(), 60, 1, &key);

        chain.queue_transaction(tx1).unwrap();
        let result = chain.queue_transaction(tx2);
        assert!(result.is_err());
    }
}
