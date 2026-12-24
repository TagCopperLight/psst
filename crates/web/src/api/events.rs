use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    extract::State,
    response::sse::{Event as Sent, KeepAlive, Sse},
};
use futures_util::{Stream, StreamExt, stream};
use psst_protocol::Event;
use serde_json::json;
use tokio::sync::{
    broadcast::{self, error::RecvError},
    watch,
};
use uuid::Uuid;

use super::{ApiResult, RecordView, Session, TopicView};
use crate::app::App;

const PING: Duration = Duration::from_secs(20);

pub async fn stream(
    State(app): State<Arc<App>>,
    session: Session,
) -> ApiResult<Sse<impl Stream<Item = Result<Sent, Infallible>>>> {
    let device = session.0.id;
    let mut connected = app.upstream.connected();
    let events = app.upstream.events();
    let removed = app.removed.subscribe();
    let first = Sent::default()
        .event("status")
        .json_data(json!({ "connected": *connected.borrow_and_update() }))?;
    let feeds = Feeds {
        device,
        connected,
        events,
        removed,
    };
    let live = stream::unfold(feeds, |mut feeds| async move {
        let sent = feeds.next().await?;
        Some((Ok(sent), feeds))
    });
    let all = stream::once(async { Ok(first) }).chain(live);
    let ping = KeepAlive::new()
        .interval(PING)
        .event(Sent::default().event("ping").data("{}"));
    Ok(Sse::new(all).keep_alive(ping))
}

fn view(event: &Event) -> anyhow::Result<Sent> {
    let (name, data) = match event {
        Event::Message(record) => (
            "message",
            serde_json::to_value(RecordView::try_from(record)?)?,
        ),
        Event::Topic(topic) => ("topic", serde_json::to_value(TopicView::try_from(topic)?)?),
        Event::Outcome(outcome) => ("outcome", serde_json::to_value(outcome)?),
    };
    Ok(Sent::default().event(name).json_data(data)?)
}

struct Feeds {
    device: Uuid,
    connected: watch::Receiver<bool>,
    events: broadcast::Receiver<Event>,
    removed: broadcast::Receiver<Uuid>,
}

impl Feeds {
    async fn next(&mut self) -> Option<Sent> {
        loop {
            tokio::select! {
                changed = self.connected.changed() => {
                    changed.ok()?;
                    let status = json!({ "connected": *self.connected.borrow_and_update() });
                    return Sent::default().event("status").json_data(status).ok();
                }
                event = self.events.recv() => match event {
                    Ok(event) => match view(&event) {
                        Ok(sent) => return Some(sent),
                        Err(error) => eprintln!("could not show an event: {error:#}"),
                    },
                    Err(RecvError::Lagged(_)) => return Some(Sent::default().event("stale").data("")),
                    Err(RecvError::Closed) => return None,
                },
                gone = self.removed.recv() => match gone {
                    Ok(id) if id == self.device => return None,
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return None,
                },
            }
        }
    }
}
