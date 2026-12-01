use std::collections::HashMap;

use anyhow::Result;
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::Store;
use crate::notify::Seen;

pub type TopicId = (String, String);

impl Store {
    pub fn cursor(&self) -> Result<i64> {
        let seq: Option<i64> = self
            .db
            .query_row("SELECT seq FROM cursor", [], |row| row.get(0))
            .optional()?;
        Ok(seq.unwrap_or(0))
    }

    pub fn set_cursor(&self, seq: i64) -> Result<()> {
        self.db.execute(
            "INSERT INTO cursor (id, seq) VALUES (0, ?1)
             ON CONFLICT (id) DO UPDATE SET seq = max(seq, excluded.seq)",
            [seq],
        )?;
        Ok(())
    }

    pub fn seen_topic(&self, source: &str, key: &str) -> Result<Option<Seen>> {
        self.db
            .query_row(
                "SELECT seq, level, acknowledged FROM seen_topics WHERE source = ?1 AND key = ?2",
                params![source, key],
                |row| Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?)),
            )
            .optional()?
            .map(|(seq, level, acknowledged)| -> Result<Seen> {
                Ok(Seen {
                    seq,
                    level: level.parse()?,
                    acknowledged,
                })
            })
            .transpose()
    }

    pub fn seen_topics(&self) -> Result<Vec<TopicId>> {
        let mut query = self.db.prepare("SELECT source, key FROM seen_topics")?;
        query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn see_topic(&self, source: &str, key: &str, seen: Seen) -> Result<()> {
        self.db.execute(
            "INSERT INTO seen_topics (source, key, seq, level, acknowledged) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (source, key) DO UPDATE SET
                 seq = excluded.seq, level = excluded.level, acknowledged = excluded.acknowledged",
            params![
                source,
                key,
                seen.seq,
                <&str>::from(seen.level),
                seen.acknowledged
            ],
        )?;
        Ok(())
    }

    pub fn unsee_topic(&self, source: &str, key: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM seen_topics WHERE source = ?1 AND key = ?2",
            params![source, key],
        )?;
        Ok(())
    }

    pub fn seen_questions(&self) -> Result<HashMap<(String, Uuid), String>> {
        let mut query = self
            .db
            .prepare("SELECT source, id, tag FROM seen_questions")?;
        query
            .query_map([], |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?)))?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn see_question(&self, source: &str, id: Uuid, tag: &str) -> Result<bool> {
        let added = self.db.execute(
            "INSERT INTO seen_questions (source, id, tag) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            params![source, id, tag],
        )?;
        Ok(added > 0)
    }

    pub fn unsee_question(&self, source: &str, id: Uuid) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "DELETE FROM seen_questions WHERE source = ?1 AND id = ?2 RETURNING tag",
                params![source, id],
                |row| row.get(0),
            )
            .optional()?)
    }
}
