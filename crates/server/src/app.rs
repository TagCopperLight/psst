use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use anyhow::{Context, Result};
use jiff::Timestamp;
use psst_protocol::{
    Level, Message, PrivateKey, PublicKey, ServerFrame, Signed, generate_key, read_key,
};
use tokio::{sync::Notify, time::sleep};

use crate::{
    settings::{SERVER, Settings},
    store::{Store, Stored},
};

pub struct App {
    store: Mutex<Store>,
    sources: HashMap<String, PublicKey>,
    key: PrivateKey,
    due_changed: Notify,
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
            store: Mutex::new(Store::open(&settings.data.join("psst.db"))?),
            sources: settings.sources,
            key,
            due_changed: Notify::new(),
        })
    }

    pub fn receive(&self, signed: Signed<Message>) -> Result<ServerFrame> {
        let id = payload_id(&signed.payload)
            .inspect_err(|error| self.record_drop(&signed.signer, &format!("{error:#}")))?;
        let refused = |reason: String| {
            self.record_drop(&signed.signer, &format!("message {id}: {reason}"));
            Ok(ServerFrame::Refused {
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
        if self.store().add(&signed.signer, &message, &signed)? == Stored::New
            && message.due.is_some()
        {
            self.due_changed.notify_one();
        }
        Ok(ServerFrame::Received {
            signer: signed.signer,
            id,
        })
    }

    pub fn record_drop(&self, signer: &str, reason: &str) {
        let summary = format!("Dropped a message from {signer:?}: {reason}");
        if let Err(error) = self.record(Message::new(Level::Warn, summary)) {
            eprintln!("could not record a dropped message: {error:#}");
        }
    }

    fn record(&self, message: Message) -> Result<()> {
        let signed = Signed::sign(SERVER, &self.key, &message)?;
        self.store().add(SERVER, &message, &signed)?;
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
            store.add_overdue(&overdue.source, &message, &signed)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::SignedDuration;

    #[tokio::test]
    async fn marks_a_topic_when_its_due_time_passes() {
        let dir = tempfile::tempdir().unwrap();
        let laptop = generate_key(&dir.path().join("laptop")).unwrap();
        let settings = Settings {
            listen: "127.0.0.1:0".parse().unwrap(),
            data: dir.path().join("data"),
            sources: HashMap::from([("laptop".into(), laptop.public_key().clone())]),
        };
        let app = std::sync::Arc::new(App::open(settings).unwrap());
        let watcher = app.clone();
        let watching = tokio::spawn(async move { watcher.watch_due().await });
        let mut message = Message::new(Level::Info, "backup done");
        message.key = Some("backup".into());
        message.due = Some(Timestamp::now() + SignedDuration::from_millis(100));
        app.receive(Signed::sign("laptop", &laptop, &message).unwrap())
            .unwrap();
        assert!(app.store().next_due().unwrap().is_some());
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(app.store().next_due().unwrap(), None);
        watching.abort();
    }
}
