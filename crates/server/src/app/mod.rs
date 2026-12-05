mod clock;
mod sources;
mod views;

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use anyhow::{Context, Result};
use psst_protocol::{Event, Level, Message, PublicKey, own_key};
use tokio::sync::{Notify, broadcast};

use crate::{
    settings::{Settings, View},
    store::{Added, Ended, Store},
};

const FEED_BUFFER: usize = 1024;

pub struct App {
    store: Mutex<Store>,
    sources: HashMap<String, PublicKey>,
    views: HashMap<String, View>,
    clock_changed: Notify,
    feed: broadcast::Sender<Event>,
    outcomes: broadcast::Sender<Ended>,
}

impl App {
    pub fn open(settings: Settings) -> Result<Self> {
        std::fs::create_dir_all(&settings.data)
            .with_context(|| format!("creating {}", settings.data.display()))?;
        let key = own_key(&settings.data.join("server.key"))?;
        eprintln!("psst server key: {}", key.public_key().to_openssh()?);
        let store = Store::open(&settings.data.join("psst.db"), settings.wake, key)?;
        Ok(Self {
            store: Mutex::new(store),
            sources: settings.sources,
            views: settings.views,
            clock_changed: Notify::new(),
            feed: broadcast::channel(FEED_BUFFER).0,
            outcomes: broadcast::channel(FEED_BUFFER).0,
        })
    }

    pub fn feed(&self) -> broadcast::Receiver<Event> {
        self.feed.subscribe()
    }

    pub fn outcomes(&self) -> broadcast::Receiver<Ended> {
        self.outcomes.subscribe()
    }

    pub(super) fn publish(&self, event: Event) {
        if self.feed.receiver_count() > 0 {
            self.feed.send(event).expect("the feed has a receiver");
        }
    }

    pub(super) fn publish_ended(&self, ended: Vec<Ended>) {
        for ended in ended {
            self.publish(Event::Outcome(ended.outcome.clone()));
            if self.outcomes.receiver_count() > 0 {
                self.outcomes
                    .send(ended)
                    .expect("the outcomes have a receiver");
            }
        }
    }

    pub fn record_drop(&self, signer: &str, reason: &str) {
        let mut message = Message::new(
            Level::Warn,
            format!("Dropped a message from {signer:?}: {reason}"),
        );
        message.key = Some("sources".into());
        self.record_or_log(message);
    }

    pub(super) fn record_or_log(&self, message: Message) {
        let recorded = self.store().record_event(&message);
        match recorded {
            Ok(Some(Added {
                record,
                topic,
                ended,
            })) => {
                self.publish(Event::Message(record));
                if let Some(topic) = topic {
                    self.publish(Event::Topic(topic));
                }
                self.publish_ended(ended);
            }
            Ok(None) => {}
            Err(error) => eprintln!("could not record {:?}: {error:#}", message.summary),
        }
    }

    pub fn check(&self) -> Result<()> {
        self.store().check()
    }

    pub(super) fn store(&self) -> MutexGuard<'_, Store> {
        self.store
            .lock()
            .expect("a thread panicked while holding the store")
    }
}
