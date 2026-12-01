use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Result, bail};
use psst_client::{ClientSocket, ViewClient};
use psst_protocol::{Event, PrivateKey, Reply, Request, Signed, SourceDown, SourceUp};
use tokio::sync::{Notify, broadcast, mpsc, oneshot, watch};

use crate::{
    notify::Notifier,
    store::{Store, lock},
};

const CATCH_UP_PAGE: u32 = 500;
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(30);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
pub const UNREACHABLE: &str = "the web app can't reach the server";

type Call = (Request, oneshot::Sender<Result<Reply, String>>);

pub struct Server {
    pub address: String,
    pub name: String,
    pub key: PrivateKey,
}

#[derive(Clone)]
pub struct Upstream {
    calls: mpsc::Sender<Call>,
    connected: watch::Receiver<bool>,
    events: broadcast::Sender<Event>,
}

impl Upstream {
    pub fn start(server: Arc<Server>, notifier: Notifier) -> Self {
        let (calls, receiver) = mpsc::channel(64);
        let (connected, watcher) = watch::channel(false);
        let events = broadcast::channel(1024).0;
        let view = View {
            server,
            notifier,
            calls: receiver,
            connected,
            events: events.clone(),
        };
        tokio::spawn(view.run());
        Self {
            calls,
            connected: watcher,
            events,
        }
    }

    pub async fn request(&self, request: Request) -> Result<Reply, String> {
        let (reply, answer) = oneshot::channel();
        self.calls
            .send((request, reply))
            .await
            .map_err(|_| "the web app is stopping".to_string())?;
        match tokio::time::timeout(REQUEST_TIMEOUT, answer).await {
            Ok(Ok(reply)) => reply,
            Ok(Err(_)) => Err(UNREACHABLE.into()),
            Err(_) => Err("the server took too long to answer".into()),
        }
    }

    pub fn connected(&self) -> watch::Receiver<bool> {
        self.connected.clone()
    }

    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
}

struct View {
    server: Arc<Server>,
    notifier: Notifier,
    calls: mpsc::Receiver<Call>,
    connected: watch::Sender<bool>,
    events: broadcast::Sender<Event>,
}

impl View {
    async fn run(mut self) {
        let mut wait = FIRST_WAIT;
        loop {
            match self.session(&mut wait).await {
                Ok(()) => return,
                Err(error) => eprintln!("lost the server: {error:#}"),
            }
            self.connected.send_replace(false);
            let pause = tokio::time::sleep(wait);
            tokio::pin!(pause);
            loop {
                tokio::select! {
                    () = &mut pause => break,
                    call = self.calls.recv() => match call {
                        Some((_, reply)) => drop(reply.send(Err(UNREACHABLE.into()))),
                        None => return,
                    },
                }
            }
            wait = (wait * 2).min(LONGEST_WAIT);
        }
    }

    async fn session(&mut self, wait: &mut Duration) -> Result<()> {
        let server = &self.server;
        let mut client = ViewClient::connect(&server.address, &server.name, &server.key).await?;
        self.catch_up(&mut client).await?;
        self.connected.send_replace(true);
        *wait = FIRST_WAIT;
        loop {
            tokio::select! {
                call = self.calls.recv() => {
                    let Some((request, reply)) = call else { return Ok(()) };
                    match client.request(request).await {
                        Ok(answer) => drop(reply.send(Ok(answer))),
                        Err(error) => {
                            drop(reply.send(Err(UNREACHABLE.into())));
                            return Err(error);
                        }
                    }
                }
                event = client.next_event() => {
                    let event = event?;
                    self.notifier.event(&event)?;
                    drop(self.events.send(event));
                }
            }
        }
    }

    async fn catch_up(&self, client: &mut ViewClient) -> Result<()> {
        loop {
            let after = self.notifier.cursor()?;
            let request = Request::Received {
                after,
                limit: CATCH_UP_PAGE,
            };
            let messages = messages(client.request(request).await?)?;
            for record in &messages {
                self.notifier.caught_up(record)?;
            }
            if messages.len() < CATCH_UP_PAGE as usize {
                break;
            }
        }
        self.notifier
            .questions(&messages(client.request(Request::Questions).await?)?)?;
        let Reply::Topics { topics } = client.request(Request::Topics).await? else {
            bail!("the server answered the topics with something else");
        };
        self.notifier.topics(&topics)
    }
}

fn messages(reply: Reply) -> Result<Vec<psst_protocol::Record>> {
    match reply {
        Reply::Messages { messages } => Ok(messages),
        other => bail!("expected messages, got {other:?}"),
    }
}

pub async fn send_outbox(server: Arc<Server>, store: Arc<Mutex<Store>>, posted: Arc<Notify>) {
    loop {
        if let Err(error) = send_pending(&server, &store).await {
            eprintln!("could not send the web app's own messages: {error:#}");
            tokio::time::sleep(LONGEST_WAIT).await;
            continue;
        }
        posted.notified().await;
    }
}

async fn send_pending(server: &Server, store: &Mutex<Store>) -> Result<()> {
    let pending = lock(store).outbox()?;
    if pending.is_empty() {
        return Ok(());
    }
    let mut socket = ClientSocket::connect(&server.address, "sources").await?;
    for message in pending {
        let signed = Signed::sign(&server.name, &server.key, &message)?;
        socket.send(&SourceUp::Message(signed)).await?;
        match socket.receive().await? {
            SourceDown::Received { .. } => {}
            SourceDown::Refused { reason, .. } => {
                eprintln!("the server refused {:?}: {reason}", message.summary);
            }
            other => bail!("unexpected answer to a message: {other:?}"),
        }
        lock(store).sent(message.id)?;
    }
    Ok(())
}
