use std::path::Path;

use anyhow::{Context, Result};
use psst_protocol::{Outcome, SERVER, Signed, SourceUp};
use rusqlite::{Connection, params};
use uuid::Uuid;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS queue (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    signer TEXT NOT NULL,
    id TEXT NOT NULL,
    frame TEXT NOT NULL,
    UNIQUE (kind, signer, id)
) STRICT;
CREATE TABLE IF NOT EXISTS sources (name TEXT PRIMARY KEY) STRICT;
CREATE TABLE IF NOT EXISTS outcomes (
    source TEXT NOT NULL,
    question TEXT NOT NULL,
    payload TEXT NOT NULL,
    sig TEXT NOT NULL,
    PRIMARY KEY (source, question)
) STRICT;
";

#[derive(Clone, Copy)]
pub enum Kind {
    Message,
    Confirmation,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Message => "message",
            Kind::Confirmation => "confirmation",
        }
    }
}

pub struct State {
    db: Connection,
}

impl State {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
    }

    pub fn enqueue(&mut self, kind: Kind, signer: &str, id: Uuid, frame: &SourceUp) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO queue (kind, signer, id, frame) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO NOTHING",
            params![
                kind.as_str(),
                signer,
                id.to_string(),
                serde_json::to_string(frame)?
            ],
        )?;
        tx.execute(
            "INSERT INTO sources (name) VALUES (?1) ON CONFLICT DO NOTHING",
            [signer],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn queued_after(&self, seq: i64) -> Result<Vec<(i64, SourceUp)>> {
        let mut query = self
            .db
            .prepare("SELECT seq, frame FROM queue WHERE seq > ?1 ORDER BY seq")?;
        let rows = query.query_map([seq], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.map(|row| {
            let (seq, frame) = row?;
            Ok((seq, serde_json::from_str(&frame)?))
        })
        .collect()
    }

    pub fn dequeue(&mut self, kind: Kind, signer: &str, id: Uuid) -> Result<()> {
        self.db.execute(
            "DELETE FROM queue WHERE kind = ?1 AND signer = ?2 AND id = ?3",
            params![kind.as_str(), signer, id.to_string()],
        )?;
        Ok(())
    }

    pub fn add_source(&mut self, name: &str) -> Result<bool> {
        let added = self.db.execute(
            "INSERT INTO sources (name) VALUES (?1) ON CONFLICT DO NOTHING",
            [name],
        )?;
        Ok(added == 1)
    }

    pub fn sources(&self) -> Result<Vec<String>> {
        let mut query = self.db.prepare("SELECT name FROM sources ORDER BY name")?;
        query
            .query_map([], |row| row.get(0))?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn keep_outcome(&mut self, outcome: &Outcome, signed: &Signed<Outcome>) -> Result<()> {
        self.db.execute(
            "INSERT INTO outcomes (source, question, payload, sig) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO NOTHING",
            params![
                outcome.source,
                outcome.question.to_string(),
                signed.payload,
                signed.sig
            ],
        )?;
        Ok(())
    }

    pub fn outcomes_for(&self, source: &str) -> Result<Vec<Signed<Outcome>>> {
        let mut query = self
            .db
            .prepare("SELECT payload, sig FROM outcomes WHERE source = ?1 ORDER BY rowid")?;
        query
            .query_map([source], |row| {
                Ok(Signed::from_parts(SERVER, row.get(0)?, row.get(1)?))
            })?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn drop_outcome(&mut self, source: &str, question: Uuid) -> Result<()> {
        self.db.execute(
            "DELETE FROM outcomes WHERE source = ?1 AND question = ?2",
            params![source, question.to_string()],
        )?;
        Ok(())
    }
}
