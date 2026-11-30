use std::path::Path;

use anyhow::{Context, Result};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS runs (script TEXT PRIMARY KEY, last INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS questions (id TEXT PRIMARY KEY, script TEXT NOT NULL) STRICT;
";

pub struct State {
    db: Connection,
}

impl State {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
    }

    pub fn last_run(&self, script: &str) -> Result<Option<Timestamp>> {
        let last: Option<i64> = self
            .db
            .query_row("SELECT last FROM runs WHERE script = ?1", [script], |row| {
                row.get(0)
            })
            .optional()?;
        last.map(|last| Ok(Timestamp::from_second(last)?))
            .transpose()
    }

    pub fn set_last_run(&self, script: &str, time: Timestamp) -> Result<()> {
        self.db.execute(
            "INSERT INTO runs (script, last) VALUES (?1, ?2)
             ON CONFLICT (script) DO UPDATE SET last = excluded.last",
            params![script, time.as_second()],
        )?;
        Ok(())
    }

    pub fn add_question(&self, id: Uuid, script: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO questions (id, script) VALUES (?1, ?2)",
            params![id.to_string(), script],
        )?;
        Ok(())
    }

    pub fn question_script(&self, id: Uuid) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT script FROM questions WHERE id = ?1",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn drop_question(&self, id: Uuid) -> Result<()> {
        self.db
            .execute("DELETE FROM questions WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }
}
