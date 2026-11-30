use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub server: String,
    #[serde(default = "default_socket")]
    pub socket: PathBuf,
    #[serde(default = "default_state")]
    pub state: PathBuf,
}

fn default_socket() -> PathBuf {
    "/run/psst/relay.sock".into()
}

fn default_state() -> PathBuf {
    "/var/lib/psst-relay".into()
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("reading the settings {}", path.display()))
    }
}
