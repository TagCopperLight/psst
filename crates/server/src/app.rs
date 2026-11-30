use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use anyhow::{Context, Result, ensure};
use jiff::Timestamp;
use psst_protocol::{
    Challenge, Confirmation, End, Event, Level, Message, Outcome, PublicKey, Reply, Request,
    Signed, SourceDown, generate_key, read_key,
};
use tokio::{
    sync::{Notify, broadcast},
    time::sleep,
};
use uuid::Uuid;

use crate::{
    settings::Settings,
    store::{Added, Ended, Forgotten, Store},
};

const FEED_BUFFER: usize = 1024;

pub struct App {
    store: Mutex<Store>,
    sources: HashMap<String, PublicKey>,
    views: HashMap<String, PublicKey>,
    clock_changed: Notify,
    feed: broadcast::Sender<Event>,
    outcomes: broadcast::Sender<Ended>,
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

    pub fn receive(&self, signed: Signed<Message>) -> Result<SourceDown> {
        let id = payload_uuid(&signed.payload, "id")
            .inspect_err(|error| self.record_drop(&signed.signer, &format!("{error:#}")))?;
        let message = match self.verify(&signed) {
            Ok(message) => message,
            Err(reason) => {
                self.record_drop(&signed.signer, &format!("message {id}: {reason}"));
                return Ok(SourceDown::Refused {
                    signer: signed.signer,
                    id,
                    reason,
                });
            }
        };
        let added = self.store().add(&signed.signer, &message, &signed)?;
        if let Some(Added {
            record,
            topic,
            ended,
        }) = added
        {
            self.publish(Event::Message(record));
            if let Some(topic) = topic {
                self.publish(Event::Topic(topic));
            }
            self.publish_ended(ended);
            if message.due.is_some() || message.form.as_ref().is_some_and(|f| f.expires.is_some()) {
                self.clock_changed.notify_one();
            }
        }
        Ok(SourceDown::Received {
            signer: signed.signer,
            id,
        })
    }

    fn verify(&self, signed: &Signed<Message>) -> Result<Message, String> {
        let key = self.sources.get(&signed.signer).ok_or("unknown source")?;
        let message = signed.open(key).map_err(|error| format!("{error:#}"))?;
        message.check().map_err(|error| format!("{error:#}"))?;
        Ok(message)
    }

    pub fn confirm(&self, signed: Signed<Confirmation>) -> Result<SourceDown> {
        let question = payload_uuid(&signed.payload, "question")?;
        let confirmed = self
            .sources
            .get(&signed.signer)
            .context("unknown source")
            .and_then(|key| signed.open(key));
        let reply = match confirmed {
            Ok(confirmation) => {
                self.store()
                    .confirm(&signed.signer, confirmation.question)?;
                SourceDown::Confirmed {
                    signer: signed.signer,
                    question,
                }
            }
            Err(error) => SourceDown::Refused {
                signer: signed.signer,
                id: question,
                reason: format!("{error:#}"),
            },
        };
        Ok(reply)
    }

    pub fn unconfirmed(&self, source: &str) -> Result<Vec<Signed<Outcome>>> {
        self.store().unconfirmed(source)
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
            Request::Questions => Reply::Messages {
                messages: store.questions()?,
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
                Err(error) => failed(format!("{error:#}")),
            },
            Request::Acknowledge { source, key } => match store.acknowledge(&source, &key)? {
                Some(topic) => {
                    self.publish(Event::Topic(topic));
                    Reply::Done
                }
                None => no_topic(&source, &key),
            },
            Request::Forget { source, key } => match store.forget(&source, &key)? {
                Some(Forgotten { topic, ended }) => {
                    self.publish(Event::Topic(topic));
                    self.publish_ended(ended);
                    Reply::Done
                }
                None => no_topic(&source, &key),
            },
            Request::Answer {
                source,
                question,
                choices,
            } => {
                let Some(form) = store.open_question(&source, question)? else {
                    return Ok(no_question(&source, question));
                };
                if let Err(error) = form.check_answer(&choices) {
                    return Ok(failed(format!("{error:#}")));
                }
                let ended = store.end(&source, question, End::Answered { choices })?;
                self.publish_ended(ended.into_iter().collect());
                Reply::Done
            }
            Request::Dismiss { source, question } => {
                match store.end(&source, question, End::Dismissed)? {
                    Some(ended) => {
                        self.publish_ended(vec![ended]);
                        Reply::Done
                    }
                    None => no_question(&source, question),
                }
            }
        })
    }

    pub fn feed(&self) -> broadcast::Receiver<Event> {
        self.feed.subscribe()
    }

    pub fn outcomes(&self) -> broadcast::Receiver<Ended> {
        self.outcomes.subscribe()
    }

    fn publish(&self, event: Event) {
        if self.feed.receiver_count() > 0 {
            self.feed.send(event).expect("the feed has a receiver");
        }
    }

    fn publish_ended(&self, ended: Vec<Ended>) {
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
        self.record_or_log(Message::new(
            Level::Warn,
            format!("Dropped a message from {signer:?}: {reason}"),
        ));
    }

    fn record_or_log(&self, message: Message) {
        let recorded = self.store().record_event(&message);
        match recorded {
            Ok(Some(record)) => self.publish(Event::Message(record)),
            Ok(None) => {}
            Err(error) => eprintln!("could not record {:?}: {error:#}", message.summary),
        }
    }

    pub async fn watch_clock(&self) -> Result<()> {
        loop {
            let changed = self.clock_changed.notified();
            let Some(next) = self.store().next_wake()? else {
                changed.await;
                continue;
            };
            let wait = std::time::Duration::try_from(next.duration_since(Timestamp::now()))
                .unwrap_or_default();
            tokio::select! {
                () = sleep(wait) => self.tick(Timestamp::now())?,
                () = changed => {}
            }
        }
    }

    fn tick(&self, now: Timestamp) -> Result<()> {
        let mut store = self.store();
        for (record, topic) in store.mark_overdue(now)? {
            self.publish(Event::Message(record));
            self.publish(Event::Topic(topic));
        }
        self.publish_ended(store.expire(now)?);
        Ok(())
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store
            .lock()
            .expect("a thread panicked while holding the store")
    }
}

fn failed(reason: String) -> Reply {
    Reply::Failed { reason }
}

fn no_topic(source: &str, key: &str) -> Reply {
    failed(format!("no topic {key:?} from {source:?}"))
}

fn no_question(source: &str, question: Uuid) -> Reply {
    failed(format!("no open question {question} from {source:?}"))
}

fn payload_uuid(payload: &str, field: &str) -> Result<Uuid> {
    let value: serde_json::Value = serde_json::from_str(payload).context("unreadable payload")?;
    let text = value[field]
        .as_str()
        .with_context(|| format!("a payload without {field}"))?;
    Ok(text.parse()?)
}
