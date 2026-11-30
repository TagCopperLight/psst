use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use anyhow::{Context, Result, ensure};
use jiff::Timestamp;
use psst_protocol::{
    Challenge, Event, Level, Message, PrivateKey, PublicKey, Reply, Request, Signed, SourceDown,
    generate_key, read_key,
};
use tokio::{
    sync::{Notify, broadcast},
    time::sleep,
};

use crate::{
    settings::{SERVER, Settings},
    store::{Added, Store},
};

const FEED_BUFFER: usize = 1024;

pub struct App {
    store: Mutex<Store>,
    sources: HashMap<String, PublicKey>,
    views: HashMap<String, PublicKey>,
    key: PrivateKey,
    due_changed: Notify,
    feed: broadcast::Sender<Event>,
}

impl App {
    pub fn open(settings: Settings) -> Result<Self> {
        std::fs::create_dir_all(&settings.data)
            .with_context(|| format!("creating {}", settings.data.display()))?;
        let key_path = settings.data.join("server.key");
        let key = if key_path.exists() {
            read_key(&key_path)?
        } else {
            generate_key(&key_path)?
        };
        Ok(Self {
            store: Mutex::new(Store::open(&settings.data.join("psst.db"), settings.wake)?),
            sources: settings.sources,
            views: settings.views,
            key,
            due_changed: Notify::new(),
            feed: broadcast::channel(FEED_BUFFER).0,
        })
    }

    pub fn receive(&self, signed: Signed<Message>) -> Result<SourceDown> {
        let id = payload_id(&signed.payload)
            .inspect_err(|error| self.record_drop(&signed.signer, &format!("{error:#}")))?;
        let refused = |reason: String| {
            self.record_drop(&signed.signer, &format!("message {id}: {reason}"));
            Ok(SourceDown::Refused {
                signer: signed.signer.clone(),
                id,
                reason,
            })
        };
        let Some(source_key) = self.sources.get(&signed.signer) else {
            return refused("unknown source".into());
        };
        let message = match signed
            .open(source_key)
            .and_then(|message| message.check().map(|()| message))
        {
            Ok(message) => message,
            Err(error) => return refused(format!("{error:#}")),
        };
        let added = self.store().add(&signed.signer, &message, &signed)?;
        if let Some(Added { record, topic }) = added {
            self.publish(Event::Message(record));
            if let Some(topic) = topic {
                self.publish(Event::Topic(topic));
            }
            if message.due.is_some() {
                self.due_changed.notify_one();
            }
        }
        Ok(SourceDown::Received {
            signer: signed.signer,
            id,
        })
    }

    pub fn log_in(&self, challenge: &Challenge, login: &Signed<Challenge>) -> Result<()> {
        let checked = self
            .views
            .get(&login.signer)
            .context("unknown view")
            .and_then(|key| login.open(key))
            .and_then(|answer| {
                ensure!(&answer == challenge, "answer to another challenge");
                Ok(())
            });
        if let Err(error) = &checked {
            let summary = format!("Refused the view {:?}: {error:#}", login.signer);
            self.record_or_log(Message::new(Level::Warn, summary));
        }
        checked
    }

    pub fn request(&self, request: Request) -> Result<Reply> {
        let mut store = self.store();
        Ok(match request {
            Request::Topics => Reply::Topics {
                topics: store.topics()?,
            },
            Request::History {
                source,
                key,
                before,
                limit,
            } => Reply::Messages {
                messages: store.history(&source, key.as_deref(), before, limit)?,
            },
            Request::Search { query, limit } => match store.search(&query, limit) {
                Ok(messages) => Reply::Messages { messages },
                Err(error) => Reply::Failed {
                    reason: format!("{error:#}"),
                },
            },
            Request::Acknowledge { source, key } => {
                self.changed(store.acknowledge(&source, &key)?, &source, &key)
            }
            Request::Forget { source, key } => {
                self.changed(store.forget(&source, &key)?, &source, &key)
            }
        })
    }

    fn changed(&self, topic: Option<psst_protocol::Topic>, source: &str, key: &str) -> Reply {
        let Some(topic) = topic else {
            return Reply::Failed {
                reason: format!("no topic {key:?} from {source:?}"),
            };
        };
        self.publish(Event::Topic(topic));
        Reply::Done
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.feed.subscribe()
    }

    fn publish(&self, event: Event) {
        if self.feed.receiver_count() > 0 {
            self.feed.send(event).expect("the feed has a receiver");
        }
    }

    pub fn record_drop(&self, signer: &str, reason: &str) {
        self.record_or_log(Message::new(
            Level::Warn,
            format!("Dropped a message from {signer:?}: {reason}"),
        ));
    }

    fn record_or_log(&self, message: Message) {
        if let Err(error) = self.record(&message) {
            eprintln!("could not record {:?}: {error:#}", message.summary);
        }
    }

    fn record(&self, message: &Message) -> Result<()> {
        let signed = Signed::sign(SERVER, &self.key, message)?;
        if let Some(Added { record, .. }) = self.store().add(SERVER, message, &signed)? {
            self.publish(Event::Message(record));
        }
        Ok(())
    }

    pub async fn watch_due(&self) -> Result<()> {
        loop {
            let changed = self.due_changed.notified();
            let Some(due) = self.store().next_due()? else {
                changed.await;
                continue;
            };
            let wait = std::time::Duration::try_from(due.duration_since(Timestamp::now()))
                .unwrap_or_default();
            tokio::select! {
                () = sleep(wait) => self.mark_overdue(Timestamp::now())?,
                () = changed => {}
            }
        }
    }

    fn mark_overdue(&self, now: Timestamp) -> Result<()> {
        let mut store = self.store();
        for overdue in store.overdue(now)? {
            let since = overdue.since.strftime("%Y-%m-%d %H:%M UTC");
            let mut message = Message::new(Level::Error, format!("No news since {since}"));
            message.key = Some(overdue.key);
            let signed = Signed::sign(SERVER, &self.key, &message)?;
            let (record, topic) = store.add_overdue(&overdue.source, &message, &signed)?;
            self.publish(Event::Message(record));
            self.publish(Event::Topic(topic));
        }
        Ok(())
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store
            .lock()
            .expect("a thread panicked while holding the store")
    }
}

fn payload_id(payload: &str) -> Result<uuid::Uuid> {
    #[derive(serde::Deserialize)]
    struct Id {
        id: uuid::Uuid,
    }
    Ok(serde_json::from_str::<Id>(payload)
        .context("a payload without an id")?
        .id)
}
