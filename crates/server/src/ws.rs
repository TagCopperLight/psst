use std::sync::Arc;

use anyhow::{Result, bail};
use axum::{
    Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{CloseFrame, Message as Frame, WebSocket, close_code},
    },
    response::Response,
    routing::get,
};
use psst_protocol::SourceFrame;

use crate::app::App;

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/sources", get(sources))
        .with_state(app)
}

async fn sources(ws: WebSocketUpgrade, State(app): State<Arc<App>>) -> Response {
    ws.on_upgrade(move |mut socket| async move {
        if let Err(error) = serve_source(&app, &mut socket).await {
            let reason = format!("{error:#}");
            eprintln!("closing a source connection: {reason}");
            let close = CloseFrame {
                code: close_code::POLICY,
                reason: reason.into(),
            };
            if let Err(error) = socket.send(Frame::Close(Some(close))).await {
                eprintln!("could not close the connection: {error}");
            }
        }
    })
}

async fn serve_source(app: &App, socket: &mut WebSocket) -> Result<()> {
    while let Some(frame) = socket.recv().await {
        let text = match frame? {
            Frame::Text(text) => text,
            Frame::Binary(_) => bail!("psst frames are text"),
            Frame::Close(_) => break,
            Frame::Ping(_) | Frame::Pong(_) => continue,
        };
        let SourceFrame::Message(signed) = serde_json::from_str(&text).inspect_err(|error| {
            app.record_drop("an unknown sender", &format!("unreadable frame: {error}"));
        })?;
        let reply = app.receive(signed)?;
        socket
            .send(Frame::Text(serde_json::to_string(&reply)?.into()))
            .await?;
    }
    Ok(())
}
