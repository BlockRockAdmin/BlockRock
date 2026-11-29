//! Exports the blocks in a node snapshot using an independently supplied trust profile.

use std::env;
use std::fs::{self, File};
use std::io::{self, BufReader, Write};
use std::path::Path;
use std::process::ExitCode;

use blockrock_core::{audit, block::Block};
use serde::Deserialize;
use tempfile::NamedTempFile;

#[derive(Deserialize)]
struct ChainFile {
    blocks: Vec<Block>,
}

fn run() -> io::Result<()> {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let [chain, profile, output] = arguments.as_slice() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "uso: export_audit CHAIN.json PROFILO.json OUTPUT.brau",
        ));
    };

    let profile = audit::TrustedProfile::from_json(&fs::read(profile)?)?;
    let chain: ChainFile = serde_json::from_reader(BufReader::new(File::open(chain)?))?;
    let bytes = audit::export(&chain.blocks, &profile).map_err(io::Error::other)?;

    let output = Path::new(output);
    let directory = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = NamedTempFile::new_in(directory)?;
    temporary.write_all(&bytes)?;
    temporary.persist(output)?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("export_audit: {error}");
            ExitCode::FAILURE
        }
    }
}
