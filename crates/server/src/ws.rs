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
use psst_protocol::{Challenge, SourceUp, ViewDown, ViewUp};
use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::broadcast::error::RecvError;

use crate::app::App;

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/sources", get(sources))
        .route("/views", get(views))
        .with_state(app)
}

async fn sources(ws: WebSocketUpgrade, State(app): State<Arc<App>>) -> Response {
    upgrade(ws, app, Peer::Source)
}

async fn views(ws: WebSocketUpgrade, State(app): State<Arc<App>>) -> Response {
    upgrade(ws, app, Peer::View)
}

#[derive(Clone, Copy, Debug)]
enum Peer {
    Source,
    View,
}

fn upgrade(ws: WebSocketUpgrade, app: Arc<App>, peer: Peer) -> Response {
    ws.on_upgrade(move |mut socket| async move {
        let served = match peer {
            Peer::Source => serve_source(&app, &mut socket).await,
            Peer::View => serve_view(&app, &mut socket).await,
        };
        if let Err(error) = served {
            let reason = format!("{error:#}");
            eprintln!("closing a {peer:?} connection: {reason}");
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
    while let Some(text) = receive_text(socket).await? {
        let SourceUp::Message(signed) = parse(&text).inspect_err(|error| {
            app.record_drop("an unknown sender", &format!("{error:#}"));
        })?;
        let reply = app.receive(signed)?;
        send(socket, &reply).await?;
    }
    Ok(())
}

async fn serve_view(app: &App, socket: &mut WebSocket) -> Result<()> {
    let challenge = Challenge::new();
    send(socket, &ViewDown::Challenge(challenge.clone())).await?;
    let Some(text) = receive_text(socket).await? else {
        return Ok(());
    };
    let ViewUp::Login(login) = parse(&text)? else {
        bail!("a view must log in first")
    };
    app.log_in(&challenge, &login)?;
    let mut feed = app.subscribe();
    send(socket, &ViewDown::Welcome).await?;
    loop {
        tokio::select! {
            text = receive_text(socket) => {
                let Some(text) = text? else { return Ok(()) };
                let ViewUp::Request { id, request } = parse(&text)? else { bail!("the view is already logged in") };
                let reply = app.request(request)?;
                send(socket, &ViewDown::Reply { id, reply }).await?;
            }
            event = feed.recv() => match event {
                Ok(event) => send(socket, &ViewDown::Event { event }).await?,
                Err(RecvError::Lagged(missed)) => bail!("the view fell {missed} events behind"),
                Err(RecvError::Closed) => bail!("the server is shutting down"),
            },
        }
    }
}

async fn receive_text(socket: &mut WebSocket) -> Result<Option<String>> {
    while let Some(frame) = socket.recv().await {
        match frame? {
            Frame::Text(text) => return Ok(Some(text.to_string())),
            Frame::Binary(_) => bail!("psst frames are text"),
            Frame::Close(_) => return Ok(None),
            Frame::Ping(_) | Frame::Pong(_) => {}
        }
    }
    Ok(None)
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T> {
    Ok(serde_json::from_str(text)?)
}

async fn send(socket: &mut WebSocket, frame: &impl Serialize) -> Result<()> {
    socket
        .send(Frame::Text(serde_json::to_string(frame)?.into()))
        .await?;
    Ok(())
}
