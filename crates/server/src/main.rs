use std::path::Path;

use anyhow::{Context, Result};
use psst_server::Settings;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .context("usage: psst-server <settings.toml>")?;
    let settings = Settings::read(Path::new(&path))?;
    let listener = TcpListener::bind(settings.listen)
        .await
        .with_context(|| format!("listening on {}", settings.listen))?;
    psst_server::serve(settings, listener).await
}
