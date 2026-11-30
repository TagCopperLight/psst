mod app;
mod settings;
mod store;
mod ws;

use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::net::TcpListener;

pub use settings::Settings;

pub async fn serve(settings: Settings, listener: TcpListener) -> Result<()> {
    let app = Arc::new(app::App::open(settings)?);
    tokio::select! {
        served = axum::serve(listener, ws::router(app.clone())) => served.context("serving"),
        watched = app.watch_clock() => watched,
    }
}
