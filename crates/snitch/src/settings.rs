use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use psst_protocol::{PublicKey, parse_public_key};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: String,
    server_key: String,
    #[serde(default = "default_key")]
    key: PathBuf,
    #[serde(default = "default_server")]
    server: String,
    #[serde(default = "default_socket")]
    socket: PathBuf,
    #[serde(default = "default_state")]
    state: PathBuf,
    #[serde(default, rename = "script")]
    scripts: Vec<Script>,
}

pub struct Settings {
    pub name: String,
    pub server_key: PublicKey,
    pub key: PathBuf,
    pub server: String,
    pub socket: PathBuf,
    pub state: PathBuf,
    pub scripts: Vec<Script>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Script {
    pub name: String,
    pub user: String,
    pub when: Option<String>,
    pub run: String,
    pub answer: Option<String>,
    pub topics: Vec<String>,
}

impl Script {
    pub fn owns(&self, key: &str) -> bool {
        let topic = key.split('/').next().unwrap_or(key);
        self.topics.iter().any(|owned| owned == topic)
    }
}

fn default_key() -> PathBuf {
    "/etc/psst/snitch.key".into()
}

fn default_server() -> String {
    "unix:/run/psst/relay.sock".into()
}

fn default_socket() -> PathBuf {
    "/run/psst-snitch/snitch.sock".into()
}

fn default_state() -> PathBuf {
    "/var/lib/psst-snitch".into()
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        let file: File = toml::from_str(&text)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        let mut names = HashSet::new();
        let mut topics = HashSet::new();
        for script in &file.scripts {
            ensure!(
                !script.name.is_empty() && !script.name.contains('/'),
                "a script's name can't be empty or hold a /: {:?}",
                script.name
            );
            ensure!(
                names.insert(&script.name),
                "two scripts are called {:?}",
                script.name
            );
            ensure!(
                !script.topics.is_empty(),
                "the script {:?} lists no topics",
                script.name
            );
            for topic in &script.topics {
                ensure!(
                    !topic.is_empty() && !topic.contains('/'),
                    "a topic can't be empty or hold a /: {topic:?}"
                );
                ensure!(
                    topic != "snitch",
                    "the topic \"snitch\" is reserved for the snitch itself"
                );
                ensure!(topics.insert(topic), "two scripts list the topic {topic:?}");
            }
        }
        Ok(Self {
            name: file.name,
            server_key: parse_public_key(&file.server_key).context("server_key")?,
            key: file.key,
            server: file.server,
            socket: file.socket,
            state: file.state,
            scripts: file.scripts,
        })
    }
}
