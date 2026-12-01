use std::path::Path;

use anyhow::{Context, Result};
use psst_protocol::check_health;
use psst_server::Settings;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<()> {
    let usage = "usage: psst-server [health] <settings.toml>";
    let mut args = std::env::args_os().skip(1);
    let first = args.next().context(usage)?;
    if first == "health" {
        let path = args.next().context(usage)?;
        return check_health(Settings::read(Path::new(&path))?.listen);
    }
    let settings = Settings::read(Path::new(&first))?;
    let listener = TcpListener::bind(settings.listen)
        .await
        .with_context(|| format!("listening on {}", settings.listen))?;
    psst_server::serve(settings, listener).await
}
