use std::{collections::HashMap, net::SocketAddr, path::Path, path::PathBuf};

use anyhow::{Context, Result, ensure};
use psst_protocol::{Level, PublicKey, SERVER, parse_public_key};
use serde::Deserialize;

pub struct Settings {
    pub listen: SocketAddr,
    pub(crate) data: PathBuf,
    pub(crate) sources: HashMap<String, PublicKey>,
    pub(crate) views: HashMap<String, View>,
    pub(crate) wake: Wake,
}

pub struct View {
    pub key: PublicKey,
    pub acts: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewEntry {
    key: String,
    #[serde(default)]
    acts: bool,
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
    views: HashMap<String, ViewEntry>,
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
            sources: file
                .sources
                .into_iter()
                .map(|(name, key)| {
                    let key = parse_key(&key, "source", &name)?;
                    Ok((name, key))
                })
                .collect::<Result<_>>()?,
            views: file
                .views
                .into_iter()
                .map(|(name, view)| {
                    let key = parse_key(&view.key, "view", &name)?;
                    Ok((
                        name,
                        View {
                            key,
                            acts: view.acts,
                        },
                    ))
                })
                .collect::<Result<_>>()?,
            wake: file.wake,
        })
    }
}

fn parse_key(key: &str, kind: &str, name: &str) -> Result<PublicKey> {
    parse_public_key(key).with_context(|| format!("{kind} {name:?}"))
}
