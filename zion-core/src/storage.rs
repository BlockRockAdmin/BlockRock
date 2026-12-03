use blockrock_core::blockchain::{Blockchain, GenesisConfig};
use std::io;
use std::path::{Path, PathBuf};

/// Where the chain lives on disk. Every accepted block is written through
/// before the request returns, so a restart resumes from the same tip instead
/// of starting a brand new chain.
#[derive(Debug, Clone)]
pub struct ChainStore {
    path: PathBuf,
}

impl ChainStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        ChainStore { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Replays the persisted blocks against the local genesis, or starts a new chain.
    pub fn load_or_create(&self, genesis: GenesisConfig) -> io::Result<Blockchain> {
        match Blockchain::load_from_file(&self.path, genesis.clone()) {
            Ok(chain) => Ok(chain),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Blockchain::new(genesis)),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, chain: &Blockchain) -> io::Result<()> {
        chain.save_to_file(&self.path)
    }
}
