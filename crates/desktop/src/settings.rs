use std::{collections::BTreeMap, path::PathBuf};

use anyhow::{Context, Result};
use psst_protocol::Level;
use serde::Deserialize;

use crate::rules::{Rule, Rules};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub server: String,
    pub name: String,
    pub key: PathBuf,
    pub web: Option<String>,
    #[serde(default = "default_lowest")]
    pub lowest: Level,
    #[serde(default)]
    pub sources: BTreeMap<String, Rule>,
    #[serde(default)]
    pub topics: BTreeMap<String, BTreeMap<String, Rule>>,
}

fn default_lowest() -> Level {
    Level::Warn
}

impl Settings {
    pub fn read(path: Option<PathBuf>) -> Result<Self> {
        let path = match path {
            Some(path) => path,
            None => config_dir()?.join("psst/desktop.toml"),
        };
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        let mut settings: Self = toml::from_str(&text)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        if let Some(folder) = path.parent() {
            settings.key = folder.join(&settings.key);
        }
        if let Some(web) = &mut settings.web {
            *web = web.trim_end_matches('/').to_string();
        }
        Ok(settings)
    }

    pub fn rules(&self) -> Rules {
        Rules {
            lowest: self.lowest,
            sources: self.sources.clone(),
            topics: self.topics.clone(),
        }
    }
}

fn config_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        return Ok(dir.into());
    }
    let home = std::env::var_os("HOME").context("neither XDG_CONFIG_HOME nor HOME is set")?;
    Ok(PathBuf::from(home).join(".config"))
}
