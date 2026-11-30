use std::{collections::HashMap, net::SocketAddr, path::Path, path::PathBuf};

use anyhow::{Context, Result, ensure};
use psst_protocol::{Level, PublicKey, parse_public_key};
use serde::Deserialize;

pub const SERVER: &str = "server";

pub struct Settings {
    pub listen: SocketAddr,
    pub(crate) data: PathBuf,
    pub(crate) sources: HashMap<String, PublicKey>,
    pub(crate) views: HashMap<String, PublicKey>,
    pub(crate) wake: Wake,
}

#[derive(Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Wake {
    #[default]
    Any,
    Higher,
}

impl Wake {
    pub fn keeps(self, acknowledged: Level, new: Level) -> bool {
        match self {
            Wake::Any => false,
            Wake::Higher => new <= acknowledged,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    listen: SocketAddr,
    data: PathBuf,
    #[serde(default)]
    wake: Wake,
    #[serde(default)]
    sources: HashMap<String, String>,
    #[serde(default)]
    views: HashMap<String, String>,
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        let file: File = toml::from_str(&text)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        ensure!(
            !file.sources.contains_key(SERVER),
            "no source can be called {SERVER:?}, the server is"
        );
        Ok(Self {
            listen: file.listen,
            data: file.data,
            sources: keys(file.sources, "source")?,
            views: keys(file.views, "view")?,
            wake: file.wake,
        })
    }
}

fn keys(named: HashMap<String, String>, kind: &str) -> Result<HashMap<String, PublicKey>> {
    named
        .into_iter()
        .map(|(name, key)| {
            let key = parse_public_key(&key).with_context(|| format!("{kind} {name:?}"))?;
            Ok((name, key))
        })
        .collect()
}
