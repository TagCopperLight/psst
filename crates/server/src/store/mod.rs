mod history;
mod questions;
mod topics;

pub use history::Filter;

use std::path::Path;

use anyhow::{Context, Result};
use jiff::Timestamp;
use psst_protocol::{Message, Outcome, PrivateKey, Record, Signed, Topic};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::settings::Wake;

const SCHEMA: &str = include_str!("schema.sql");
const MIGRATIONS: [&str; 1] = [
    "ALTER TABLE messages ADD COLUMN level TEXT NOT NULL DEFAULT '';
     UPDATE messages SET level = payload ->> '$.level';",
];
const RECORD: &str = "m.rowid, m.source, m.signer, m.payload, m.sig";
const TOPIC: &str =
    "SELECT t.key, t.acknowledged IS NOT NULL, t.forgotten, m.rowid, m.source, m.signer, m.payload, m.sig
    FROM topics t JOIN messages m ON m.source = t.source AND m.id = t.state";

pub struct Store {
    db: Connection,
    wake: Wake,
    key: PrivateKey,
}

#[derive(Debug, PartialEq)]
pub struct Added {
    pub record: Record,
    pub topic: Option<Topic>,
    pub ended: Vec<Ended>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct Ended {
    pub outcome: Outcome,
    pub signed: Signed<Outcome>,
}

#[derive(Debug, PartialEq)]
pub struct Forgotten {
    pub topic: Topic,
    pub ended: Vec<Ended>,
}

impl Store {
    pub fn open(path: &Path, wake: Wake, key: PrivateKey) -> Result<Self> {
        let db = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        migrate(&db)?;
        Ok(Self { db, wake, key })
    }

    pub fn check(&self) -> Result<()> {
        self.db
            .prepare("SELECT 1 FROM sqlite_schema LIMIT 1")?
            .exists([])?;
        Ok(())
    }

    pub fn next_wake(&self) -> Result<Option<Timestamp>> {
        let next: Option<i64> = self.db.query_row(
            "SELECT min(time) FROM (
                 SELECT min(due) AS time FROM topics
                 UNION ALL SELECT min(expires) FROM questions WHERE open
             )",
            [],
            |row| row.get(0),
        )?;
        next.map(timestamp).transpose()
    }
}

fn migrate(db: &Connection) -> Result<()> {
    let fresh = !db
        .prepare("SELECT 1 FROM sqlite_schema WHERE name = 'messages'")?
        .exists([])?;
    db.execute_batch(SCHEMA)?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if !fresh {
        for migration in &MIGRATIONS[usize::try_from(version)?..] {
            db.execute_batch(migration)?;
        }
    }
    db.execute_batch(&format!("PRAGMA user_version = {}", MIGRATIONS.len()))?;
    Ok(())
}

fn insert(
    tx: &Transaction,
    source: &str,
    message: &Message,
    signed: &Signed<Message>,
) -> Result<Option<Record>> {
    let added = tx.execute(
        "INSERT INTO messages (source, id, signer, payload, sig, key, time, level)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT DO NOTHING",
        params![
            source,
            message.id.to_string(),
            signed.signer,
            signed.payload,
            signed.sig,
            message.key,
            nanos(message.time)?,
            <&str>::from(message.level),
        ],
    )?;
    if added == 0 {
        return Ok(None);
    }
    let seq = tx.last_insert_rowid();
    let body = message
        .body
        .as_ref()
        .filter(|body| body.media_type.starts_with("text/"))
        .and_then(|body| std::str::from_utf8(&body.data).ok());
    tx.execute(
        "INSERT INTO messages_text (rowid, summary, body) VALUES (?1, ?2, ?3)",
        params![seq, message.summary, body],
    )?;
    Ok(Some(Record {
        seq,
        source: source.into(),
        signer: signed.signer.clone(),
        payload: signed.payload.clone(),
        sig: signed.sig.clone(),
    }))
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
        source: row.get(4)?,
        state: Record {
            seq: row.get(3)?,
            source: row.get(4)?,
            signer: row.get(5)?,
            payload: row.get(6)?,
            sig: row.get(7)?,
        },
    })
}

fn record_row(row: &Row) -> rusqlite::Result<Record> {
    Ok(Record {
        seq: row.get(0)?,
        source: row.get(1)?,
        signer: row.get(2)?,
        payload: row.get(3)?,
        sig: row.get(4)?,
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
    use psst_protocol::{Level, generate_key};

    use super::*;

    #[test]
    fn an_older_database_gets_its_messages_levels() {
        let dir = tempfile::tempdir().unwrap();
        let key = generate_key(&dir.path().join("server.key")).unwrap();
        let path = dir.path().join("psst.db");
        let message = Message::new(Level::Warn, "disk full");
        let signed = Signed::sign("laptop", &key, &message).unwrap();
        let old = Connection::open(&path).unwrap();
        old.execute_batch(&SCHEMA.replace("    level TEXT NOT NULL,\n", ""))
            .unwrap();
        old.execute(
            "INSERT INTO messages (source, id, signer, payload, sig, time) VALUES ('laptop', ?1, 'laptop', ?2, ?3, 0)",
            params![message.id.to_string(), signed.payload, signed.sig],
        )
        .unwrap();
        drop(old);
        let store = Store::open(&path, Wake::Any, key).unwrap();
        let filter = |level| history::Filter {
            source: None,
            key: None,
            level: Some(level),
            text: None,
            before: None,
            limit: 10,
        };
        assert_eq!(store.history(filter(Level::Warn)).unwrap().len(), 1);
        assert!(store.history(filter(Level::Error)).unwrap().is_empty());
    }
}
