//! Prepares a temporary authority seed for the Linux P2P collaudo.

use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use std::env;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;

fn main() -> io::Result<()> {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let [author] = arguments.as_slice() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "uso: os_fixture DIRECTORY_A",
        ));
    };

    let key = SigningKey::generate(&mut OsRng);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(Path::new(author).join("authority.key"))?
        .write_all(&key.to_bytes())?;

    println!("{}", hex::encode(key.verifying_key().to_bytes()));
    Ok(())
}
