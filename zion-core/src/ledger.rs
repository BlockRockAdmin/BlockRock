//! La strada per cui una transazione entra in catena.
//!
//! REST e gRPC sono due porte sullo stesso nodo: se ognuna avesse la propria
//! copia di questa sequenza, prima o poi divergerebbero — e la regola che
//! protegge il conto di conio finirebbe su una porta sola.

use blockrock_core::{
    blockchain::{Blockchain, ChainError},
    transaction::Transaction,
};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

use crate::api::rest::BlockAnnouncer;
use crate::identity::NodeIdentity;
use crate::network::sync::BlockAnnouncement;
use crate::storage::ChainStore;

/// Ogni quanto il nodo chiude un blocco. Vive qui e non in `main` perche' e'
/// una proprieta' del nodo: il tick la usa per il proprio intervallo, e l'API
/// per dire a un client saturato fra quanto ha senso riprovare.
pub const BLOCK_TIME: Duration = Duration::from_secs(5);

/// Transazione accettata: il suo id e quante ne restano in attesa.
pub struct Queued {
    pub id: String,
    pub pending: usize,
}

/// Distingue una richiesta malfatta da un guasto del nodo, così ogni
/// interfaccia la traduce nel proprio codice d'errore senza indovinare.
#[derive(Debug)]
pub enum SubmitError {
    /// Il chiamante ha sbagliato: firma, nonce, fondi, duplicato. Riprovare
    /// tale e quale non cambiera' l'esito.
    Rejected(ChainError),
    RegistrationEndpoint,
    /// Il nodo e' momentaneamente pieno. Non e' colpa della transazione, che
    /// tornera' accettabile appena il prossimo blocco svuota il mempool: va
    /// distinta da `Rejected` perche' e' l'unico caso in cui il client deve
    /// riprovare, e con un'attesa.
    Busy(String),
    /// Il nodo non ce l'ha fatta: per esempio un blocco sigillato ma non
    /// persistito, che non e' colpa di chi ha inviato.
    Internal(String),
}

impl std::fmt::Display for SubmitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SubmitError::Rejected(error) => error.fmt(f),
            SubmitError::RegistrationEndpoint => {
                write!(f, "submit registrations via POST /accounts")
            }
            SubmitError::Busy(message) | SubmitError::Internal(message) => write!(f, "{}", message),
        }
    }
}

/// Accoda la transazione e, se il mempool viene sigillato, persiste il blocco e
/// lo annuncia ai peer.
pub async fn submit(
    transaction: Transaction,
    blockchain: &Arc<Mutex<Blockchain>>,
    identity: &NodeIdentity,
    store: &ChainStore,
    announcer: &BlockAnnouncer,
) -> Result<Queued, SubmitError> {
    if transaction.is_registration() {
        return Err(SubmitError::RegistrationEndpoint);
    }
    queue(transaction, blockchain, identity, store, announcer).await
}

pub(crate) async fn queue(
    transaction: Transaction,
    blockchain: &Arc<Mutex<Blockchain>>,
    identity: &NodeIdentity,
    store: &ChainStore,
    announcer: &BlockAnnouncer,
) -> Result<Queued, SubmitError> {
    let id = transaction.id.clone();
    let mut chain = blockchain.lock().await;
    chain.queue_transaction(transaction).map_err(|error| {
        match error {
            // Il pool pieno e' una condizione del nodo, non un difetto della
            // transazione: dirlo come "richiesta malformata" direbbe al client
            // di non riprovare, che e' l'opposto di quello che serve.
            ChainError::MempoolFull { .. } => SubmitError::Busy(error.to_string()),
            _ => SubmitError::Rejected(error),
        }
    })?;

    let pending = chain.pending_count();

    // Si sigilla subito solo quando il lotto e' gia' pieno: cosi' una raffica
    // non aspetta il tick, ma il traffico normale si accumula e finisce in
    // blocchi con piu' di una transazione dentro. Prima si sigillava a ogni
    // invio, quindi ogni transazione otteneva un blocco tutto suo e il tick
    // da 5 secondi trovava sempre il mempool vuoto.
    // Followers accept and gossip the batch, but cannot seal it themselves.
    let worth_sealing = chain.is_worth_sealing()
        && chain.authority_key(&identity.name) == Some(&identity.signing_key.verifying_key());
    drop(chain);

    if worth_sealing {
        seal_pending(blockchain, identity, store, announcer).await?;
    }

    Ok(Queued { id, pending })
}

/// Sigilla tutto cio' che e' in attesa, persiste il blocco e lo annuncia.
///
/// E' quello che fa il tick periodico, e vive qui per due motivi: il tick e
/// l'invio condividono la stessa sequenza di persistenza e annuncio, e finche'
/// era inline dentro `node.rs` nessun test poteva chiudere un blocco senza
/// reimplementarla.
///
/// Restituisce l'indice del blocco, o `None` se non c'era niente da sigillare.
pub async fn seal_pending(
    blockchain: &Arc<Mutex<Blockchain>>,
    identity: &NodeIdentity,
    store: &ChainStore,
    announcer: &BlockAnnouncer,
) -> Result<Option<u32>, SubmitError> {
    let mut chain = blockchain.lock().await;
    let sealed = chain
        .seal_mempool(&identity.name, &identity.signing_key)
        .map_err(|e| SubmitError::Internal(e.to_string()))?;

    let Some(index) = sealed else {
        return Ok(None);
    };

    store.save(&chain).map_err(|error| {
        SubmitError::Internal(format!("block sealed but not persisted: {}", error))
    })?;

    if let Some(block) = chain.blocks().last() {
        let announcement = BlockAnnouncement {
            block: block.clone(),
        };
        drop(chain);
        let _ = announcer.try_send(announcement);
    }

    Ok(Some(index))
}
