use anyhow::{Context, Result};
use jiff::Timestamp;
use psst_protocol::{End, Level, Message, Record, SERVER, Signed, Topic};
use rusqlite::{OptionalExtension, params};

use super::{
    Added, Forgotten, Store, TOPIC, insert, nanos,
    questions::{ask, end, open_questions_on},
    read_topic, timestamp, topic_row,
};
use crate::settings::Wake;

impl Store {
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
        let ended = match &message.form {
            Some(form) => ask(&tx, &self.key, source, message, form)?,
            None => Vec::new(),
        };
        tx.commit()?;
        Ok(Some(Added {
            record,
            topic,
            ended,
        }))
    }

    pub fn record_event(&mut self, message: &Message) -> Result<Option<Record>> {
        let signed = Signed::sign(SERVER, &self.key, message)?;
        Ok(self
            .add(SERVER, message, &signed)?
            .map(|added| added.record))
    }

    pub fn mark_overdue(&mut self, now: Timestamp) -> Result<Vec<(Record, Topic)>> {
        let wake = self.wake;
        let tx = self.db.transaction()?;
        let overdue: Vec<(String, String, i64, Option<String>)> = {
            let mut query = tx.prepare(
                "SELECT source, key, news_time, acknowledged FROM topics WHERE due <= ?1",
            )?;
            query
                .query_map([nanos(now)?], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut marked = Vec::new();
        for (source, key, since, acknowledged) in overdue {
            let since = timestamp(since)?.strftime("%Y-%m-%d %H:%M UTC");
            let mut message = Message::new(Level::Error, format!("No news since {since}"));
            message.key = Some(key.clone());
            let signed = Signed::sign(SERVER, &self.key, &message)?;
            let record = insert(&tx, &source, &message, &signed)?
                .context("the overdue message already exists")?;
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
            let topic = read_topic(&tx, &source, &key)?.context("the overdue topic vanished")?;
            marked.push((record, topic));
        }
        tx.commit()?;
        Ok(marked)
    }

    pub fn acknowledge(
        &mut self,
        source: &str,
        key: &str,
        acknowledged: bool,
    ) -> Result<Option<Topic>> {
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE topics SET acknowledged = CASE WHEN ?3 THEN level END
             WHERE source = ?1 AND key = ?2",
            params![source, key, acknowledged],
        )?;
        let topic = read_topic(&tx, source, key)?;
        tx.commit()?;
        Ok(topic)
    }

    pub fn forget(&mut self, source: &str, key: &str) -> Result<Option<Forgotten>> {
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE topics SET forgotten = 1, acknowledged = NULL, due = NULL
             WHERE source = ?1 AND key = ?2",
            params![source, key],
        )?;
        let Some(topic) = read_topic(&tx, source, key)? else {
            return Ok(None);
        };
        let mut ended = Vec::new();
        for (id, _) in open_questions_on(&tx, source, key)? {
            ended.extend(end(&tx, &self.key, source, id, End::Dismissed)?);
        }
        tx.commit()?;
        Ok(Some(Forgotten { topic, ended }))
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
