use std::path::Path;

use anyhow::{Context, Result};
use psst_relay::{Relay, Settings};

#[tokio::main]
async fn main() -> Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .context("usage: psst-relay <settings.toml>")?;
    let settings = Settings::read(Path::new(&path))?;
    Relay::bind(settings)?.run().await
}
