use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use ssh_key::{Algorithm, LineEnding, rand_core::OsRng};
pub use ssh_key::{PrivateKey, PublicKey};

pub fn read_key(path: &Path) -> Result<PrivateKey> {
    let key = PrivateKey::read_openssh_file(path)
        .with_context(|| format!("reading the key {}", path.display()))?;
    ensure!(
        !key.is_encrypted(),
        "the key {} has a passphrase",
        path.display()
    );
    ensure_ed25519(key.algorithm(), path.display())?;
    Ok(key)
}

pub fn generate_key(path: &Path) -> Result<PrivateKey> {
    let key = PrivateKey::random(&mut OsRng, Algorithm::Ed25519)?;
    key.write_openssh_file(path, LineEnding::LF)
        .with_context(|| format!("writing the key {}", path.display()))?;
    Ok(key)
}

pub fn own_key(path: &Path) -> Result<PrivateKey> {
    if path.exists() {
        read_key(path)
    } else {
        generate_key(path)
    }
}

pub fn parse_public_key(text: &str) -> Result<PublicKey> {
    let key = PublicKey::from_openssh(text).with_context(|| format!("reading the key {text:?}"))?;
    ensure_ed25519(key.algorithm(), text)?;
    Ok(key)
}

fn ensure_ed25519(algorithm: Algorithm, what: impl std::fmt::Display) -> Result<()> {
    if algorithm != Algorithm::Ed25519 {
        bail!("{what} is a {algorithm} key, psst takes only Ed25519");
    }
    Ok(())
}
