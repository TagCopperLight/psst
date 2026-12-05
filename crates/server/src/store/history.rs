use anyhow::{Result, ensure};
use jiff::Timestamp;
use psst_protocol::{Activity, Level, Record};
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

const MOST_BINS: u32 = 1000;

impl Store {
    pub fn history(&self, filter: Filter) -> Result<Vec<Record>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {RECORD} FROM messages m
             LEFT JOIN topics t ON t.source = m.source AND t.key = m.key
             WHERE (?1 IS NULL OR m.source = ?1) AND (?2 IS NULL OR m.key = ?2)
               AND (?2 IS NOT NULL OR COALESCE(t.forgotten, 0) = 0)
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

    pub fn activity(&self, since: Timestamp, until: Timestamp, bins: u32) -> Result<Vec<Activity>> {
        ensure!(since < until, "the activity ends before it starts");
        let span = nanos(until)? - nanos(since)?;
        ensure!(
            span.checked_mul(i64::from(bins)).is_some(),
            "the activity spans too long for {bins} bins"
        );
        ensure!(
            (1..=MOST_BINS).contains(&bins),
            "the activity needs between 1 and {MOST_BINS} bins"
        );
        let mut query = self.db.prepare(
            "SELECT t.source, t.key, (m.time - ?1) * ?3 / (?2 - ?1),
                    max(CASE m.level WHEN 'debug' THEN 0 WHEN 'info' THEN 1 WHEN 'warn' THEN 2 ELSE 3 END)
             FROM topics t JOIN messages m ON m.source = t.source AND m.key = t.key
             WHERE NOT t.forgotten AND m.time >= ?1 AND m.time < ?2
             GROUP BY 1, 2, 3 ORDER BY 1, 2",
        )?;
        let rows = query.query_map(params![nanos(since)?, nanos(until)?, bins], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, u32>(2)?,
                row.get::<_, u8>(3)?,
            ))
        })?;
        let mut topics: Vec<Activity> = Vec::new();
        for row in rows {
            let (source, key, bin, level) = row?;
            if topics
                .last()
                .is_none_or(|last| last.source != source || last.key != key)
            {
                topics.push(Activity {
                    source,
                    key,
                    bins: vec![None; usize::try_from(bins)?],
                });
            }
            topics.last_mut().expect("pushed above").bins[usize::try_from(bin)?] =
                Some(Level::ALL[usize::from(level)]);
        }
        Ok(topics)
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
