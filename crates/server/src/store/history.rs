use anyhow::Result;
use jiff::Timestamp;
use psst_protocol::Record;
use rusqlite::params;

use super::{RECORD, Store, nanos, record_row};

impl Store {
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
}
