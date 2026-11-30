use std::path::Path;

use anyhow::{Context, Result};
use jiff::Timestamp;
use psst_protocol::{Level, Message, Record, Signed, Topic};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::settings::Wake;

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
CREATE VIRTUAL TABLE IF NOT EXISTS messages_text USING fts5 (summary, body, content = '');
CREATE TABLE IF NOT EXISTS topics (
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    state TEXT NOT NULL,
    level TEXT NOT NULL,
    news_time INTEGER NOT NULL,
    due INTEGER,
    acknowledged TEXT,
    forgotten INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (source, key)
) STRICT;
CREATE INDEX IF NOT EXISTS topics_by_due ON topics (due) WHERE due IS NOT NULL;
";

const RECORD: &str = "m.source, m.signer, m.payload, m.sig";
const TOPIC: &str =
    "SELECT t.key, t.acknowledged IS NOT NULL, t.forgotten, m.source, m.signer, m.payload, m.sig
    FROM topics t JOIN messages m ON m.source = t.source AND m.id = t.state";

pub struct Store {
    db: Connection,
    wake: Wake,
}

#[derive(Debug, PartialEq)]
pub struct Added {
    pub record: Record,
    pub topic: Option<Topic>,
}

#[derive(Debug, PartialEq)]
pub struct Overdue {
    pub source: String,
    pub key: String,
    pub since: Timestamp,
}

impl Store {
    pub fn open(path: &Path, wake: Wake) -> Result<Self> {
        let db = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db, wake })
    }

    pub fn add(
        &mut self,
        source: &str,
        message: &Message,
        signed: &Signed<Message>,
    ) -> Result<Option<Added>> {
        let wake = self.wake;
        let tx = self.db.transaction()?;
        let Some(record) = insert(&tx, source, message, signed)? else {
            return Ok(None);
        };
        let mut topic = None;
        if let Some(key) = &message.key {
            let time = nanos(message.time)?;
            let current: Option<(i64, Option<String>)> = tx
                .query_row(
                    "SELECT news_time, acknowledged FROM topics WHERE source = ?1 AND key = ?2",
                    params![source, key],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let acknowledged = match current {
                Some((news_time, _)) if time < news_time => None,
                Some((_, acknowledged)) => {
                    Some(still_acknowledged(wake, acknowledged, message.level)?)
                }
                None => Some(None),
            };
            if let Some(acknowledged) = acknowledged {
                tx.execute(
                    "INSERT INTO topics (source, key, state, level, news_time, due, acknowledged)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT (source, key) DO UPDATE SET
                         state = excluded.state, level = excluded.level, news_time = excluded.news_time,
                         due = excluded.due, acknowledged = excluded.acknowledged, forgotten = 0",
                    params![
                        source,
                        key,
                        message.id.to_string(),
                        <&str>::from(message.level),
                        time,
                        message.due.map(nanos).transpose()?,
                        acknowledged,
                    ],
                )?;
                topic = read_topic(&tx, source, key)?;
            }
        }
        tx.commit()?;
        Ok(Some(Added { record, topic }))
    }

    pub fn add_overdue(
        &mut self,
        source: &str,
        message: &Message,
        signed: &Signed<Message>,
    ) -> Result<(Record, Topic)> {
        let wake = self.wake;
        let key = message
            .key
            .as_deref()
            .context("an overdue message has no key")?;
        let tx = self.db.transaction()?;
        let record =
            insert(&tx, source, message, signed)?.context("the overdue message already exists")?;
        let acknowledged: Option<String> = tx.query_row(
            "SELECT acknowledged FROM topics WHERE source = ?1 AND key = ?2",
            params![source, key],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE topics SET state = ?3, level = ?4, due = NULL, acknowledged = ?5
             WHERE source = ?1 AND key = ?2",
            params![
                source,
                key,
                message.id.to_string(),
                <&str>::from(message.level),
                still_acknowledged(wake, acknowledged, message.level)?,
            ],
        )?;
        let topic = read_topic(&tx, source, key)?.context("the overdue topic vanished")?;
        tx.commit()?;
        Ok((record, topic))
    }

    pub fn acknowledge(&mut self, source: &str, key: &str) -> Result<Option<Topic>> {
        self.update_topic("acknowledged = level", source, key)
    }

    pub fn forget(&mut self, source: &str, key: &str) -> Result<Option<Topic>> {
        self.update_topic(
            "forgotten = 1, acknowledged = NULL, due = NULL",
            source,
            key,
        )
    }

    fn update_topic(&mut self, set: &str, source: &str, key: &str) -> Result<Option<Topic>> {
        let tx = self.db.transaction()?;
        tx.execute(
            &format!("UPDATE topics SET {set} WHERE source = ?1 AND key = ?2"),
            params![source, key],
        )?;
        let topic = read_topic(&tx, source, key)?;
        tx.commit()?;
        Ok(topic)
    }

    pub fn topics(&self) -> Result<Vec<Topic>> {
        let mut query = self.db.prepare(&format!(
            "{TOPIC} WHERE NOT t.forgotten ORDER BY m.time DESC"
        ))?;
        query
            .query_map([], topic_row)?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn history(
        &self,
        source: &str,
        key: Option<&str>,
        before: Option<Timestamp>,
        limit: u32,
    ) -> Result<Vec<Record>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {RECORD} FROM messages m
             WHERE m.source = ?1 AND (?2 IS NULL OR m.key = ?2) AND (?3 IS NULL OR m.time < ?3)
             ORDER BY m.time DESC LIMIT ?4"
        ))?;
        let before = before.map(nanos).transpose()?;
        query
            .query_map(params![source, key, before, limit], record_row)?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn search(&self, text: &str, limit: u32) -> Result<Vec<Record>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {RECORD} FROM messages_text JOIN messages m ON m.rowid = messages_text.rowid
             WHERE messages_text MATCH ?1 ORDER BY m.time DESC LIMIT ?2"
        ))?;
        query
            .query_map(params![text, limit], record_row)?
            .map(|row| Ok(row?))
            .collect()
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
) -> Result<Option<Record>> {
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
    if added == 0 {
        return Ok(None);
    }
    let body = message
        .body
        .as_ref()
        .filter(|body| body.media_type.starts_with("text/"))
        .and_then(|body| std::str::from_utf8(&body.data).ok());
    tx.execute(
        "INSERT INTO messages_text (rowid, summary, body) VALUES (last_insert_rowid(), ?1, ?2)",
        params![message.summary, body],
    )?;
    Ok(Some(Record {
        source: source.into(),
        signer: signed.signer.clone(),
        payload: signed.payload.clone(),
        sig: signed.sig.clone(),
    }))
}

fn still_acknowledged(
    wake: Wake,
    acknowledged: Option<String>,
    new: Level,
) -> Result<Option<String>> {
    let Some(acknowledged) = acknowledged else {
        return Ok(None);
    };
    Ok(wake
        .keeps(acknowledged.parse()?, new)
        .then_some(acknowledged))
}

fn read_topic(db: &Connection, source: &str, key: &str) -> Result<Option<Topic>> {
    Ok(db
        .query_row(
            &format!("{TOPIC} WHERE t.source = ?1 AND t.key = ?2"),
            params![source, key],
            topic_row,
        )
        .optional()?)
}

fn topic_row(row: &Row) -> rusqlite::Result<Topic> {
    Ok(Topic {
        key: row.get(0)?,
        acknowledged: row.get(1)?,
        forgotten: row.get(2)?,
        source: row.get(3)?,
        state: Record {
            source: row.get(3)?,
            signer: row.get(4)?,
            payload: row.get(5)?,
            sig: row.get(6)?,
        },
    })
}

fn record_row(row: &Row) -> rusqlite::Result<Record> {
    Ok(Record {
        source: row.get(0)?,
        signer: row.get(1)?,
        payload: row.get(2)?,
        sig: row.get(3)?,
    })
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
    use psst_protocol::{Body, PrivateKey};

    struct Fixture {
        store: Store,
        key: PrivateKey,
        _dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new(wake: Wake) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(&dir.path().join("psst.db"), wake).unwrap();
            let key = psst_protocol::generate_key(&dir.path().join("key")).unwrap();
            Self {
                store,
                key,
                _dir: dir,
            }
        }

        fn add(&mut self, message: &Message) -> Option<Added> {
            let signed = Signed::sign("laptop", &self.key, message).unwrap();
            self.store.add("laptop", message, &signed).unwrap()
        }

        fn overdue(&mut self) -> Message {
            let mut alarm = Message::new(Level::Error, "no news");
            alarm.key = Some("backup".into());
            let signed = Signed::sign("server", &self.key, &alarm).unwrap();
            self.store.add_overdue("laptop", &alarm, &signed).unwrap();
            alarm
        }

        fn topic(&self) -> Topic {
            read_topic(&self.store.db, "laptop", "backup")
                .unwrap()
                .unwrap()
        }

        fn state(&self) -> Message {
            self.topic().state.message().unwrap()
        }
    }

    fn on_backup(level: Level, time: Timestamp, due: Option<Timestamp>) -> Message {
        let mut message = Message::new(level, "backup done");
        message.key = Some("backup".into());
        message.time = time;
        message.due = due;
        message
    }

    fn now_on_backup(level: Level) -> Message {
        on_backup(level, Timestamp::now(), None)
    }

    #[test]
    fn a_message_sent_twice_is_kept_once() {
        let mut fixture = Fixture::new(Wake::Any);
        let message = Message::new(Level::Info, "hello");
        assert!(fixture.add(&message).is_some());
        assert_eq!(fixture.add(&message), None);
    }

    #[test]
    fn a_late_older_message_leaves_the_state() {
        let mut fixture = Fixture::new(Wake::Any);
        let now = Timestamp::now();
        let newer = on_backup(Level::Info, now, None);
        fixture.add(&newer);
        let older = on_backup(Level::Info, now - SignedDuration::from_hours(1), None);
        assert_eq!(fixture.add(&older).unwrap().topic, None);
        assert_eq!(fixture.state(), newer);
    }

    #[test]
    fn a_passed_due_time_is_reported_once_until_news_comes() {
        let mut fixture = Fixture::new(Wake::Any);
        let now = Timestamp::now();
        let hours = SignedDuration::from_hours;
        let first = on_backup(Level::Info, now - hours(2), Some(now - hours(1)));
        fixture.add(&first);
        let overdue = fixture.store.overdue(now).unwrap();
        let expected = Overdue {
            source: "laptop".into(),
            key: "backup".into(),
            since: first.time,
        };
        assert_eq!(overdue, [expected]);

        let alarm = fixture.overdue();
        assert_eq!(fixture.state(), alarm);
        assert_eq!(fixture.store.next_due().unwrap(), None);

        let made_before_due = on_backup(
            Level::Info,
            now - SignedDuration::from_mins(90),
            Some(now + hours(1)),
        );
        fixture.add(&made_before_due);
        assert_eq!(fixture.state(), made_before_due);
        assert_eq!(fixture.store.next_due().unwrap(), made_before_due.due);
    }

    #[test]
    fn any_message_wakes_an_acknowledged_topic_by_default() {
        let mut fixture = Fixture::new(Wake::Any);
        fixture.add(&now_on_backup(Level::Error));
        assert!(
            fixture
                .store
                .acknowledge("laptop", "backup")
                .unwrap()
                .unwrap()
                .acknowledged
        );
        fixture.add(&now_on_backup(Level::Debug));
        assert!(!fixture.topic().acknowledged);
    }

    #[test]
    fn only_a_higher_level_than_acknowledged_wakes_when_set() {
        let mut fixture = Fixture::new(Wake::Higher);
        fixture.add(&now_on_backup(Level::Warn));
        fixture.store.acknowledge("laptop", "backup").unwrap();
        fixture.add(&now_on_backup(Level::Info));
        fixture.add(&now_on_backup(Level::Warn));
        assert!(fixture.topic().acknowledged);
        fixture.overdue();
        assert!(!fixture.topic().acknowledged);
    }

    #[test]
    fn a_forgotten_topic_stops_waiting_and_comes_back_with_news() {
        let mut fixture = Fixture::new(Wake::Any);
        let now = Timestamp::now();
        fixture.add(&on_backup(
            Level::Info,
            now,
            Some(now + SignedDuration::from_hours(1)),
        ));
        fixture.store.forget("laptop", "backup").unwrap();
        assert!(fixture.store.topics().unwrap().is_empty());
        assert_eq!(fixture.store.next_due().unwrap(), None);
        fixture.add(&now_on_backup(Level::Info));
        assert_eq!(fixture.store.topics().unwrap().len(), 1);
    }

    #[test]
    fn search_reads_summaries_and_text_bodies_only() {
        let mut fixture = Fixture::new(Wake::Any);
        let mut diff = Message::new(Level::Info, "drift found");
        diff.body = Some(Body {
            media_type: "text/x-diff".into(),
            data: b"+ kernel parameter".to_vec(),
        });
        let mut image = Message::new(Level::Info, "screenshot");
        image.body = Some(Body {
            media_type: "image/png".into(),
            data: b"kernel".to_vec(),
        });
        fixture.add(&diff);
        fixture.add(&image);
        let found = |text| fixture.store.search(text, 10).unwrap().len();
        assert_eq!(found("kernel"), 1);
        assert_eq!(found("drift"), 1);
        assert_eq!(found("screenshot"), 1);
    }
}
