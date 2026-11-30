use std::{collections::HashMap, net::SocketAddr, path::Path, path::PathBuf};

use anyhow::{Context, Result, ensure};
use psst_protocol::{PublicKey, parse_public_key};
use serde::Deserialize;

pub const SERVER: &str = "server";

pub struct Settings {
    pub listen: SocketAddr,
    pub(crate) data: PathBuf,
    pub(crate) sources: HashMap<String, PublicKey>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    listen: SocketAddr,
    data: PathBuf,
    #[serde(default)]
    sources: HashMap<String, String>,
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        let file: File = toml::from_str(&text)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        let mut sources = HashMap::new();
        for (name, key) in file.sources {
            ensure!(
                name != SERVER,
                "no source can be called {SERVER:?}, the server is"
            );
            let key = parse_public_key(&key).with_context(|| format!("source {name:?}"))?;
            sources.insert(name, key);
        }
        Ok(Self {
            listen: file.listen,
            data: file.data,
            sources,
        })
    }
}
