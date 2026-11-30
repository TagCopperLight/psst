use std::path::Path;

use anyhow::{Context, Result};
use jiff::Timestamp;
use psst_protocol::{
    End, Form, Level, Message, Outcome, PrivateKey, Record, SERVER, Signed, Topic,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use uuid::Uuid;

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
CREATE TABLE IF NOT EXISTS questions (
    source TEXT NOT NULL,
    id TEXT NOT NULL,
    key TEXT,
    time INTEGER NOT NULL,
    expires INTEGER,
    open INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (source, id)
) STRICT;
CREATE INDEX IF NOT EXISTS open_questions ON questions (source, key) WHERE open;
CREATE INDEX IF NOT EXISTS expiring_questions ON questions (expires) WHERE open AND expires IS NOT NULL;
CREATE TABLE IF NOT EXISTS outcomes (
    source TEXT NOT NULL,
    question TEXT NOT NULL,
    payload TEXT NOT NULL,
    sig TEXT NOT NULL,
    confirmed INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (source, question)
) STRICT;
";

const RECORD: &str = "m.source, m.signer, m.payload, m.sig";
const TOPIC: &str =
    "SELECT t.key, t.acknowledged IS NOT NULL, t.forgotten, m.source, m.signer, m.payload, m.sig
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
        db.execute_batch(SCHEMA)?;
        Ok(Self { db, wake, key })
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

    pub fn acknowledge(&mut self, source: &str, key: &str) -> Result<Option<Topic>> {
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE topics SET acknowledged = level WHERE source = ?1 AND key = ?2",
            params![source, key],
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

    pub fn topics(&self) -> Result<Vec<Topic>> {
        let mut query = self.db.prepare(&format!(
            "{TOPIC} WHERE NOT t.forgotten ORDER BY m.time DESC"
        ))?;
        query
            .query_map([], topic_row)?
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

fn ask(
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

fn open_questions_on(tx: &Transaction, source: &str, key: &str) -> Result<Vec<(Uuid, i64)>> {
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

fn end(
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
    use psst_protocol::{Body, Item};

    struct Fixture {
        store: Store,
        key: PrivateKey,
        _dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new(wake: Wake) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let key = psst_protocol::generate_key(&dir.path().join("key")).unwrap();
            let store = Store::open(&dir.path().join("psst.db"), wake, key.clone()).unwrap();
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

        fn ask(&mut self, time: Timestamp) -> (Message, Vec<Ended>) {
            let mut question = on_backup(Level::Info, time, None);
            let choices = vec!["yes".into(), "no".into()];
            question.form = Some(Form {
                items: vec![Item {
                    label: "apply".into(),
                    choices,
                }],
                expires: None,
            });
            let ended = self.add(&question).unwrap().ended;
            (question, ended)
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

    fn hours(count: i64) -> SignedDuration {
        SignedDuration::from_hours(count)
    }

    fn ends(ended: &[Ended]) -> Vec<(Uuid, End)> {
        ended
            .iter()
            .map(|e| (e.outcome.question, e.outcome.end.clone()))
            .collect()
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
        let older = on_backup(Level::Info, now - hours(1), None);
        assert_eq!(fixture.add(&older).unwrap().topic, None);
        assert_eq!(fixture.state(), newer);
    }

    #[test]
    fn a_passed_due_time_is_reported_once_until_news_comes() {
        let mut fixture = Fixture::new(Wake::Any);
        let now = Timestamp::now();
        let first = on_backup(Level::Info, now - hours(2), Some(now - hours(1)));
        fixture.add(&first);
        let marked = fixture.store.mark_overdue(now).unwrap();
        assert_eq!(marked.len(), 1);
        let alarm = fixture.state();
        assert_eq!(
            (alarm.level, fixture.topic().state.signer.as_str()),
            (Level::Error, SERVER)
        );
        assert!(alarm.summary.starts_with("No news since"));
        assert!(fixture.store.mark_overdue(now).unwrap().is_empty());

        let made_before_due = on_backup(
            Level::Info,
            now - SignedDuration::from_mins(90),
            Some(now + hours(1)),
        );
        fixture.add(&made_before_due);
        assert_eq!(fixture.state(), made_before_due);
        assert_eq!(fixture.store.next_wake().unwrap(), made_before_due.due);
    }

    #[test]
    fn any_message_wakes_an_acknowledged_topic_by_default() {
        let mut fixture = Fixture::new(Wake::Any);
        fixture.add(&now_on_backup(Level::Error));
        let acknowledged = fixture
            .store
            .acknowledge("laptop", "backup")
            .unwrap()
            .unwrap();
        assert!(acknowledged.acknowledged);
        fixture.add(&now_on_backup(Level::Debug));
        assert!(!fixture.topic().acknowledged);
    }

    #[test]
    fn only_a_higher_level_than_acknowledged_wakes_when_set() {
        let mut fixture = Fixture::new(Wake::Higher);
        let now = Timestamp::now();
        fixture.add(&on_backup(Level::Warn, now - hours(3), None));
        fixture.store.acknowledge("laptop", "backup").unwrap();
        fixture.add(&on_backup(Level::Info, now - hours(2), None));
        fixture.add(&on_backup(
            Level::Warn,
            now - hours(2),
            Some(now - hours(1)),
        ));
        assert!(fixture.topic().acknowledged);
        fixture.store.mark_overdue(now).unwrap();
        assert!(!fixture.topic().acknowledged);
    }

    #[test]
    fn a_forgotten_topic_stops_waiting_and_comes_back_with_news() {
        let mut fixture = Fixture::new(Wake::Any);
        let now = Timestamp::now();
        fixture.add(&on_backup(Level::Info, now, Some(now + hours(1))));
        let (question, _) = fixture.ask(now);
        let forgotten = fixture.store.forget("laptop", "backup").unwrap().unwrap();
        assert_eq!(ends(&forgotten.ended), [(question.id, End::Dismissed)]);
        assert!(fixture.store.topics().unwrap().is_empty());
        assert_eq!(fixture.store.next_wake().unwrap(), None);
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

    #[test]
    fn a_newer_question_on_a_key_replaces_the_older_one_whatever_arrives_first() {
        let mut fixture = Fixture::new(Wake::Any);
        let now = Timestamp::now();
        let (first, _) = fixture.ask(now - hours(1));
        let (second, ended) = fixture.ask(now);
        assert_eq!(ends(&ended), [(first.id, End::Replaced { by: second.id })]);
        let (late, ended) = fixture.ask(now - hours(2));
        assert_eq!(ends(&ended), [(late.id, End::Replaced { by: second.id })]);
        assert_eq!(fixture.store.questions().unwrap().len(), 1);
    }

    #[test]
    fn a_question_ends_once_and_its_outcome_waits_for_confirmation() {
        let mut fixture = Fixture::new(Wake::Any);
        let (question, _) = fixture.ask(Timestamp::now());
        let answered = End::Answered {
            choices: vec!["yes".into()],
        };
        let ended = fixture
            .store
            .end("laptop", question.id, answered)
            .unwrap()
            .unwrap();
        assert_eq!(
            fixture
                .store
                .end("laptop", question.id, End::Dismissed)
                .unwrap(),
            None
        );
        assert_eq!(
            fixture.store.unconfirmed("laptop").unwrap(),
            std::slice::from_ref(&ended.signed)
        );
        assert_eq!(
            ended.signed.open(fixture.key.public_key()).unwrap(),
            ended.outcome
        );
        fixture.store.confirm("laptop", question.id).unwrap();
        assert!(fixture.store.unconfirmed("laptop").unwrap().is_empty());
    }

    #[test]
    fn a_question_expires_at_its_time() {
        let mut fixture = Fixture::new(Wake::Any);
        let now = Timestamp::now();
        let mut question = Message::new(Level::Info, "apply?");
        let choices = vec!["yes".into()];
        let expires = Some(now + hours(1));
        question.form = Some(Form {
            items: vec![Item {
                label: "apply".into(),
                choices,
            }],
            expires,
        });
        fixture.add(&question);
        assert_eq!(fixture.store.next_wake().unwrap(), expires);
        assert!(fixture.store.expire(now).unwrap().is_empty());
        let ended = fixture.store.expire(now + hours(2)).unwrap();
        assert_eq!(ends(&ended), [(question.id, End::Expired)]);
    }
}
