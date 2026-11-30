use anyhow::Result;
use jiff::Timestamp;
use psst_protocol::{End, Form, Message, Outcome, PrivateKey, Record, SERVER, Signed};
use rusqlite::{OptionalExtension, Transaction, params};
use uuid::Uuid;

use super::{Ended, RECORD, Store, nanos, record_row};

impl Store {
    pub fn expire(&mut self, now: Timestamp) -> Result<Vec<Ended>> {
        let tx = self.db.transaction()?;
        let expired: Vec<(String, String)> = {
            let mut query =
                tx.prepare("SELECT source, id FROM questions WHERE open AND expires <= ?1")?;
            query
                .query_map([nanos(now)?], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut ended = Vec::new();
        for (source, id) in expired {
            ended.extend(end(&tx, &self.key, &source, id.parse()?, End::Expired)?);
        }
        tx.commit()?;
        Ok(ended)
    }

    pub fn open_question(&self, source: &str, id: Uuid) -> Result<Option<Form>> {
        let payload: Option<String> = self
            .db
            .query_row(
                "SELECT m.payload FROM questions q JOIN messages m ON m.source = q.source AND m.id = q.id
                 WHERE q.source = ?1 AND q.id = ?2 AND q.open",
                params![source, id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(payload) = payload else {
            return Ok(None);
        };
        let message: Message = serde_json::from_str(&payload)?;
        Ok(message.form)
    }

    pub fn end(&mut self, source: &str, id: Uuid, how: End) -> Result<Option<Ended>> {
        let tx = self.db.transaction()?;
        let ended = end(&tx, &self.key, source, id, how)?;
        tx.commit()?;
        Ok(ended)
    }

    pub fn confirm(&mut self, source: &str, question: Uuid) -> Result<()> {
        self.db.execute(
            "UPDATE outcomes SET confirmed = 1 WHERE source = ?1 AND question = ?2",
            params![source, question.to_string()],
        )?;
        Ok(())
    }

    pub fn unconfirmed(&self, source: &str) -> Result<Vec<Signed<Outcome>>> {
        let mut query = self.db.prepare(
            "SELECT payload, sig FROM outcomes WHERE source = ?1 AND NOT confirmed ORDER BY rowid",
        )?;
        query
            .query_map([source], |row| {
                Ok(Signed::from_parts(SERVER, row.get(0)?, row.get(1)?))
            })?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn questions(&self) -> Result<Vec<Record>> {
        let mut query = self.db.prepare(&format!(
            "SELECT {RECORD} FROM questions q JOIN messages m ON m.source = q.source AND m.id = q.id
             WHERE q.open ORDER BY m.time DESC"
        ))?;
        query
            .query_map([], record_row)?
            .map(|row| Ok(row?))
            .collect()
    }
}

pub(super) fn ask(
    tx: &Transaction,
    key: &PrivateKey,
    source: &str,
    message: &Message,
    form: &Form,
) -> Result<Vec<Ended>> {
    let time = nanos(message.time)?;
    tx.execute(
        "INSERT INTO questions (source, id, key, time, expires) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            source,
            message.id.to_string(),
            message.key,
            time,
            form.expires.map(nanos).transpose()?,
        ],
    )?;
    let Some(topic) = &message.key else {
        return Ok(Vec::new());
    };
    let mut ended = Vec::new();
    for (other, other_time) in open_questions_on(tx, source, topic)? {
        if other == message.id {
            continue;
        }
        let (old, new) = if other_time <= time {
            (other, message.id)
        } else {
            (message.id, other)
        };
        ended.extend(end(tx, key, source, old, End::Replaced { by: new })?);
    }
    Ok(ended)
}

pub(super) fn open_questions_on(
    tx: &Transaction,
    source: &str,
    key: &str,
) -> Result<Vec<(Uuid, i64)>> {
    let mut query =
        tx.prepare("SELECT id, time FROM questions WHERE source = ?1 AND key = ?2 AND open")?;
    let rows = query.query_map(params![source, key], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    rows.map(|row| {
        let (id, time) = row?;
        Ok((id.parse()?, time))
    })
    .collect()
}

pub(super) fn end(
    tx: &Transaction,
    key: &PrivateKey,
    source: &str,
    question: Uuid,
    how: End,
) -> Result<Option<Ended>> {
    let closed = tx.execute(
        "UPDATE questions SET open = 0 WHERE source = ?1 AND id = ?2 AND open",
        params![source, question.to_string()],
    )?;
    if closed == 0 {
        return Ok(None);
    }
    let outcome = Outcome {
        source: source.into(),
        question,
        time: Timestamp::now(),
        end: how,
    };
    let signed = Signed::sign(SERVER, key, &outcome)?;
    tx.execute(
        "INSERT INTO outcomes (source, question, payload, sig) VALUES (?1, ?2, ?3, ?4)",
        params![source, question.to_string(), signed.payload, signed.sig],
    )?;
    Ok(Some(Ended { outcome, signed }))
}
