use std::{net::SocketAddr, path::Path, path::PathBuf};

use anyhow::{Context, Result, ensure};
use jiff::SignedDuration;
use serde::Deserialize;
use webauthn_rs::prelude::Url;

pub struct Settings {
    pub name: String,
    pub server: String,
    pub listen: SocketAddr,
    pub origin: Url,
    pub data: PathBuf,
    pub session: SignedDuration,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: String,
    server: String,
    listen: SocketAddr,
    origin: Url,
    data: PathBuf,
    #[serde(default = "default_session_days")]
    session_days: u16,
}

fn default_session_days() -> u16 {
    30
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        let file: File = toml::from_str(&text)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        ensure!(
            file.origin.path() == "/" && file.origin.host_str().is_some(),
            "origin must be the address browsers open, such as https://psst.example.com"
        );
        Ok(Self {
            name: file.name,
            server: file.server,
            listen: file.listen,
            origin: file.origin,
            data: file.data,
            session: SignedDuration::from_hours(24 * i64::from(file.session_days)),
        })
    }
}
