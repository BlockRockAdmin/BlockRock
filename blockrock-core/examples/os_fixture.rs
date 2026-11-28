//! Prepares the authority seed and the follower's genesis for the Linux VM test.

use blockrock_core::blockchain::Blockchain;
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use std::env;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;

fn main() -> io::Result<()> {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let [author, follower] = arguments.as_slice() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "uso: os_fixture DIRECTORY_A DIRECTORY_B",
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

    let mut chain = Blockchain::new_single("blockrock".into());
    chain.register_authority("blockrock", key.verifying_key());
    chain.authority = "follower".into();
    chain.validate().map_err(io::Error::other)?;
    chain.save_to_file(Path::new(follower).join("chain.json"))?;
    println!("{}", hex::encode(key.verifying_key().to_bytes()));
    Ok(())
}
