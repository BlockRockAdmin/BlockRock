//! Converts a trusted BRAU audit profile from JSON to BRPF v1.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use blockrock_core::audit::TrustedProfile;
use tempfile::NamedTempFile;

fn run() -> io::Result<()> {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let [profile, output] = arguments.as_slice() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "uso: profile_brpf PROFILO.json OUTPUT.brpf",
        ));
    };
    let bytes = TrustedProfile::from_json(&fs::read(profile)?)?.to_brpf()?;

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
            eprintln!("profile_brpf: {error}");
            ExitCode::FAILURE
        }
    }
}
