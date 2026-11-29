use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=boot.asm");
    println!("cargo:rerun-if-changed=linker.ld");
    println!("cargo:rerun-if-env-changed=NASM");
    if env::var("TARGET").as_deref() != Ok("x86_64-unknown-none")
        || env::var_os("CARGO_FEATURE_BARE_METAL").is_none()
    {
        return;
    }

    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let object = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("boot.o");
    let assembler = env::var_os("NASM").unwrap_or_else(|| "nasm".into());
    let status = Command::new(assembler)
        .args(["-f", "elf64", "boot.asm", "-o"])
        .arg(&object)
        .status()
        .expect("could not launch NASM");
    assert!(status.success(), "NASM could not assemble boot.asm");

    println!(
        "cargo:rustc-link-arg-bin=verifier=-T{}",
        root.join("linker.ld").display()
    );
    println!("cargo:rustc-link-arg-bin=verifier={}", object.display());
}
