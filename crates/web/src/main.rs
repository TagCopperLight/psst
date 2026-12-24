mod api;
mod app;
mod assets;
mod cache;
mod notify;
mod push;
mod settings;
mod store;
mod upstream;

#[cfg(test)]
mod tests;

use std::{path::PathBuf, sync::Arc};

use anyhow::{Result, bail};
use axum::{Router, middleware};
use clap::{Parser, Subcommand};
use tower_http::compression::CompressionLayer;

use crate::{
    app::{App, open_store},
    settings::Settings,
    store::{Approval, normalize_code},
};

#[derive(Parser)]
#[command(name = "psst-web", about = "Serve psst to browsers and notify phones")]
struct Cli {
    #[arg(long, default_value = "/etc/psst/web.toml")]
    settings: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Serve the web app")]
    Serve,
    #[command(about = "Exit with an error unless the running web app answers and reads its data")]
    Health,
    #[command(about = "Approve the browser showing this code, as a device that acts")]
    Approve {
        #[arg(required = true, help = "The code, spaces allowed")]
        code: Vec<String>,
        #[arg(long, help = "The device's name [default: the one its browser gave]")]
        name: Option<String>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    rustls::crypto::ring::default_provider()
        .install_default()
        .map_err(|_| anyhow::anyhow!("a TLS backend was already installed"))?;
    let settings = Settings::read(&cli.settings)?;
    match cli.command {
        Command::Serve => serve(settings).await,
        Command::Health => psst_protocol::check_health(settings.listen),
        Command::Approve { code, name } => approve(&settings, &code.concat(), name),
    }
}

async fn serve(settings: Settings) -> Result<()> {
    let listener = tokio::net::TcpListener::bind(settings.listen).await?;
    let app = App::start(settings)?;
    eprintln!("psst-web listening on {}", listener.local_addr()?);
    axum::serve(listener, router(app)).await?;
    Ok(())
}

fn router(app: Arc<App>) -> Router {
    api::router(app)
        .fallback(assets::serve)
        .layer(middleware::from_fn(cache::revalidate))
        .layer(CompressionLayer::new())
}

fn approve(settings: &Settings, code: &str, name: Option<String>) -> Result<()> {
    let store = open_store(settings)?;
    let code = normalize_code(code);
    let Some(pairing) = store.waiting_pairing(&code)? else {
        bail!("no browser is waiting with the code {code}");
    };
    let approval = Approval {
        name: name.unwrap_or(pairing.hint),
        acts: true,
        approver: "the web app's container".into(),
    };
    store.approve(&code, &approval)?;
    println!(
        "Approved {}: its browser now asks for a passkey.",
        approval.name
    );
    Ok(())
}
