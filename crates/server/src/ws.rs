use std::{collections::HashSet, sync::Arc};

use anyhow::{Result, bail};
use axum::{
    Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{CloseFrame, Message as Frame, WebSocket, close_code},
    },
    http::StatusCode,
    response::Response,
    routing::get,
};
use psst_protocol::{Challenge, HEALTH, SourceDown, SourceUp, ViewDown, ViewUp};
use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::broadcast::error::RecvError;

use crate::app::App;

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/sources", get(sources))
        .route("/views", get(views))
        .route(HEALTH, get(health))
        .with_state(app)
}

async fn health(State(app): State<Arc<App>>) -> (StatusCode, String) {
    match app.check() {
        Ok(()) => (StatusCode::OK, "ok".into()),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, format!("{error:#}")),
    }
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
    let mut outcomes = app.outcomes();
    let mut subscribed = HashSet::new();
    loop {
        tokio::select! {
            text = receive_text(socket) => {
                let Some(text) = text? else { return Ok(()) };
                let frame = parse(&text).inspect_err(|error| {
                    app.record_drop("an unknown sender", &format!("{error:#}"));
                })?;
                match frame {
                    SourceUp::Message(signed) => send(socket, &app.receive(signed)?).await?,
                    SourceUp::Confirm(signed) => send(socket, &app.confirm(signed)?).await?,
                    SourceUp::Subscribe { sources } => {
                        for source in sources {
                            for outcome in app.unconfirmed(&source)? {
                                send(socket, &SourceDown::Outcome(outcome)).await?;
                            }
                            subscribed.insert(source);
                        }
                    }
                }
            }
            ended = outcomes.recv() => match ended {
                Ok(ended) if subscribed.contains(&ended.outcome.source) => {
                    send(socket, &SourceDown::Outcome(ended.signed)).await?;
                }
                Ok(_) => {}
                Err(RecvError::Lagged(missed)) => bail!("the source fell {missed} outcomes behind"),
                Err(RecvError::Closed) => bail!("the server is shutting down"),
            },
        }
    }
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
    let acts = app.log_in(&challenge, &login)?;
    let mut feed = app.feed();
    send(socket, &ViewDown::Welcome).await?;
    loop {
        tokio::select! {
            text = receive_text(socket) => {
                let Some(text) = text? else { return Ok(()) };
                let ViewUp::Request { id, request } = parse(&text)? else { bail!("the view is already logged in") };
                let reply = app.request(request, acts)?;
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
