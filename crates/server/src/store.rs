use std::path::Path;

use anyhow::{Context, Result};
use jiff::Timestamp;
use psst_protocol::{Message, Signed};
use rusqlite::{Connection, Transaction, params};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS messages (
    source TEXT NOT NULL,
    id TEXT NOT NULL,
    signer TEXT NOT NULL,
    payload TEXT NOT NULL,
    sig TEXT NOT NULL,
    key TEXT,
    time INTEGER NOT NULL,
    PRIMARY KEY (source, id)
) STRICT;
CREATE INDEX IF NOT EXISTS messages_by_key ON messages (source, key, time);
CREATE TABLE IF NOT EXISTS topics (
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    state TEXT NOT NULL,
    news_time INTEGER NOT NULL,
    due INTEGER,
    PRIMARY KEY (source, key)
) STRICT;
CREATE INDEX IF NOT EXISTS topics_by_due ON topics (due) WHERE due IS NOT NULL;
";

pub struct Store {
    db: Connection,
}

#[derive(Debug, PartialEq)]
pub enum Stored {
    New,
    Duplicate,
}

#[derive(Debug, PartialEq)]
pub struct Overdue {
    pub source: String,
    pub key: String,
    pub since: Timestamp,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
    }

    pub fn add(
        &mut self,
        source: &str,
        message: &Message,
        signed: &Signed<Message>,
    ) -> Result<Stored> {
        let tx = self.db.transaction()?;
        if !insert(&tx, source, message, signed)? {
            return Ok(Stored::Duplicate);
        }
        if let Some(key) = &message.key {
            tx.execute(
                "INSERT INTO topics (source, key, state, news_time, due)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (source, key) DO UPDATE SET
                     state = iif(excluded.news_time >= news_time, excluded.state, state),
                     due = iif(excluded.news_time >= news_time, excluded.due, due),
                     news_time = max(excluded.news_time, news_time)",
                params![
                    source,
                    key,
                    message.id.to_string(),
                    nanos(message.time)?,
                    message.due.map(nanos).transpose()?,
                ],
            )?;
        }
        tx.commit()?;
        Ok(Stored::New)
    }

    pub fn add_overdue(
        &mut self,
        source: &str,
        message: &Message,
        signed: &Signed<Message>,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        insert(&tx, source, message, signed)?;
        tx.execute(
            "UPDATE topics SET state = ?3, due = NULL WHERE source = ?1 AND key = ?2",
            params![source, message.key, message.id.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn next_due(&self) -> Result<Option<Timestamp>> {
        let due: Option<i64> = self
            .db
            .query_row("SELECT min(due) FROM topics", [], |row| row.get(0))?;
        due.map(timestamp).transpose()
    }

    pub fn overdue(&self, now: Timestamp) -> Result<Vec<Overdue>> {
        let mut query = self
            .db
            .prepare("SELECT source, key, news_time FROM topics WHERE due <= ?1")?;
        let rows = query.query_map([nanos(now)?], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (source, key, since) = row?;
            Ok(Overdue {
                source,
                key,
                since: timestamp(since)?,
            })
        })
        .collect()
    }
}

fn insert(
    tx: &Transaction,
    source: &str,
    message: &Message,
    signed: &Signed<Message>,
) -> Result<bool> {
    let added = tx.execute(
        "INSERT INTO messages (source, id, signer, payload, sig, key, time)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING",
        params![
            source,
            message.id.to_string(),
            signed.signer,
            signed.payload,
            signed.sig,
            message.key,
            nanos(message.time)?,
        ],
    )?;
    Ok(added == 1)
}

fn nanos(time: Timestamp) -> Result<i64> {
    i64::try_from(time.as_nanosecond()).with_context(|| format!("{time} is out of range"))
}

fn timestamp(nanos: i64) -> Result<Timestamp> {
    Ok(Timestamp::from_nanosecond(nanos.into())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::SignedDuration;
    use psst_protocol::{Level, PrivateKey};

    struct Fixture {
        store: Store,
        key: PrivateKey,
        _dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(&dir.path().join("psst.db")).unwrap();
            let key = psst_protocol::generate_key(&dir.path().join("key")).unwrap();
            Self {
                store,
                key,
                _dir: dir,
            }
        }

        fn add(&mut self, message: &Message) -> Stored {
            let signed = Signed::sign("laptop", &self.key, message).unwrap();
            self.store.add("laptop", message, &signed).unwrap()
        }

        fn state(&self) -> (String, Option<i64>) {
            self.store
                .db
                .query_row(
                    "SELECT state, due FROM topics WHERE source = 'laptop' AND key = 'backup'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap()
        }
    }

    fn on_backup(time: Timestamp, due: Option<Timestamp>) -> Message {
        let mut message = Message::new(Level::Info, "backup done");
        message.key = Some("backup".into());
        message.time = time;
        message.due = due;
        message
    }

    #[test]
    fn a_message_sent_twice_is_kept_once() {
        let mut fixture = Fixture::new();
        let message = Message::new(Level::Info, "hello");
        assert_eq!(fixture.add(&message), Stored::New);
        assert_eq!(fixture.add(&message), Stored::Duplicate);
    }

    #[test]
    fn a_late_older_message_leaves_the_state() {
        let mut fixture = Fixture::new();
        let now = Timestamp::now();
        let newer = on_backup(now, None);
        let older = on_backup(now - SignedDuration::from_hours(1), None);
        fixture.add(&newer);
        fixture.add(&older);
        assert_eq!(fixture.state().0, newer.id.to_string());
    }

    #[test]
    fn a_passed_due_time_is_reported_once_until_news_comes() {
        let mut fixture = Fixture::new();
        let now = Timestamp::now();
        let first = on_backup(
            now - SignedDuration::from_hours(2),
            Some(now - SignedDuration::from_hours(1)),
        );
        fixture.add(&first);
        let overdue = fixture.store.overdue(now).unwrap();
        assert_eq!(
            overdue,
            [Overdue {
                source: "laptop".into(),
                key: "backup".into(),
                since: first.time
            }]
        );

        let mut alarm = Message::new(Level::Error, "no news");
        alarm.key = Some("backup".into());
        let signed = Signed::sign("server", &fixture.key, &alarm).unwrap();
        fixture
            .store
            .add_overdue("laptop", &alarm, &signed)
            .unwrap();
        assert_eq!(fixture.state(), (alarm.id.to_string(), None));
        assert!(fixture.store.overdue(now).unwrap().is_empty());

        let news = on_backup(
            now - SignedDuration::from_minutes(90),
            Some(now + SignedDuration::from_hours(1)),
        );
        fixture.add(&news);
        assert_eq!(fixture.state().0, news.id.to_string());
        assert_eq!(fixture.store.next_due().unwrap(), news.due);
    }
}
