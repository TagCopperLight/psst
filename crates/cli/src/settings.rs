use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub server: String,
    pub name: String,
    pub key: PathBuf,
}

impl Settings {
    pub fn read(path: Option<PathBuf>) -> Result<Self> {
        let path = match path {
            Some(path) => path,
            None => config_dir()?.join("psst/cli.toml"),
        };
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        let mut settings: Self = toml::from_str(&text)
            .with_context(|| format!("reading the settings {}", path.display()))?;
        if let Some(folder) = path.parent() {
            settings.key = folder.join(&settings.key);
        }
        Ok(settings)
    }
}

fn config_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        return Ok(dir.into());
    }
    let home = std::env::var_os("HOME").context("neither XDG_CONFIG_HOME nor HOME is set")?;
    Ok(PathBuf::from(home).join(".config"))
}
