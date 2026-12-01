use anyhow::Result;
use jiff::Timestamp;
use psst_protocol::{Level, Record};
use rusqlite::params;

use super::{RECORD, Store, nanos, record_row};

pub struct Filter<'a> {
    pub source: Option<&'a str>,
    pub key: Option<&'a str>,
    pub level: Option<Level>,
    pub text: Option<&'a str>,
    pub before: Option<Timestamp>,
    pub limit: u32,
}

impl Store {
    pub fn history(&self, filter: Filter) -> Result<Vec<Record>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {RECORD} FROM messages m
             WHERE (?1 IS NULL OR m.source = ?1) AND (?2 IS NULL OR m.key = ?2)
               AND (?3 IS NULL OR m.level IN (SELECT value FROM json_each(?3)))
               AND (?4 IS NULL OR m.rowid IN (SELECT rowid FROM messages_text WHERE messages_text MATCH ?4))
               AND (?5 IS NULL OR m.time < ?5)
             ORDER BY m.time DESC LIMIT ?6"
        ))?;
        let levels = filter
            .level
            .map(|lowest| {
                let levels: Vec<Level> = Level::ALL
                    .into_iter()
                    .filter(|level| *level >= lowest)
                    .collect();
                serde_json::to_string(&levels)
            })
            .transpose()?;
        let before = filter.before.map(nanos).transpose()?;
        query
            .query_map(
                params![
                    filter.source,
                    filter.key,
                    levels,
                    filter.text,
                    before,
                    filter.limit
                ],
                record_row,
            )?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn received(&self, after: i64, limit: u32) -> Result<Vec<Record>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {RECORD} FROM messages m WHERE m.rowid > ?1 ORDER BY m.rowid LIMIT ?2"
        ))?;
        query
            .query_map(params![after, limit], record_row)?
            .map(|row| Ok(row?))
            .collect()
    }
}
