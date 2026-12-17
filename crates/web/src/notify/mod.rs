mod rules;

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::Result;
use psst_protocol::{Event, Level, Message, Outcome, Record, Topic};
use uuid::Uuid;

use rules::{Change, TopicNow, topic_change};
pub use rules::{Rules, Seen};

use crate::{
    push::{Payload, Pusher, Sent},
    store::{Store, lock},
};

#[derive(Clone)]
pub struct Notifier {
    store: Arc<Mutex<Store>>,
    pusher: Arc<Pusher>,
}

impl Notifier {
    pub fn new(store: Arc<Mutex<Store>>, pusher: Arc<Pusher>) -> Self {
        Self { store, pusher }
    }

    pub fn event(&self, event: &Event) -> Result<()> {
        self.run(|store, out| match event {
            Event::Message(record) => message(store, out, record, true),
            Event::Topic(topic) => self::topic(store, out, topic),
            Event::Outcome(outcome) => ended(store, out, outcome),
        })
    }

    pub fn caught_up(&self, record: &Record) -> Result<()> {
        self.run(|store, out| message(store, out, record, false))
    }

    pub fn questions(&self, open: &[Record]) -> Result<()> {
        self.run(|store, out| questions(store, out, open))
    }

    pub fn topics(&self, topics: &[Topic]) -> Result<()> {
        self.run(|store, out| {
            for topic in topics {
                self::topic(store, out, topic)?;
            }
            let listed: HashSet<_> = topics
                .iter()
                .map(|topic| (topic.source.as_str(), topic.key.as_str()))
                .collect();
            for (source, key) in store.seen_topics()? {
                if !listed.contains(&(source.as_str(), key.as_str())) {
                    store.unsee_topic(&source, &key)?;
                    out.push(Payload::Close {
                        tag: topic_tag(&source, &key),
                    });
                }
            }
            Ok(())
        })
    }

    fn run(&self, decide: impl FnOnce(&Store, &mut Vec<Payload>) -> Result<()>) -> Result<()> {
        let mut payloads = Vec::new();
        let subscriptions = {
            let store = self.store();
            decide(&store, &mut payloads)?;
            if payloads.is_empty() {
                return Ok(());
            }
            store.subscriptions()?
        };
        for payload in payloads {
            for (device, subscription) in &subscriptions {
                self.send(*device, subscription.clone(), payload.clone());
            }
        }
        Ok(())
    }

    fn send(&self, device: Uuid, subscription: String, payload: Payload) {
        let notifier = self.clone();
        tokio::spawn(async move {
            match notifier.pusher.send(&subscription, &payload).await {
                Ok(Sent::Delivered | Sent::Skipped) => {}
                Ok(Sent::Gone) => {
                    if let Err(error) = notifier.store().set_subscription(device, None) {
                        eprintln!("could not drop the subscription of {device}: {error:#}");
                    }
                }
                Err(error) => eprintln!("could not notify {device}: {error:#}"),
            }
        });
    }

    pub fn cursor(&self) -> Result<i64> {
        self.store().cursor()
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        lock(&self.store)
    }
}

fn message(store: &Store, out: &mut Vec<Payload>, record: &Record, live: bool) -> Result<()> {
    if record.seq <= store.cursor()? {
        return Ok(());
    }
    let message = record.message()?;
    if message.form.is_some() {
        if live {
            ask(store, out, record, &message)?;
        }
    } else if message.key.is_none() {
        let lowest = store.rules()?.lowest(&record.source, None);
        if lowest.is_some_and(|lowest| message.level >= lowest) {
            let tag = format!("message:{}/{}", record.source, message.id);
            out.push(show(tag, &message, &record.source, "/timeline".into()));
        }
    }
    store.set_cursor(record.seq)
}

fn questions(store: &Store, out: &mut Vec<Payload>, open: &[Record]) -> Result<()> {
    let mut still_open = HashSet::new();
    for record in open {
        let message = record.message()?;
        still_open.insert((record.source.clone(), message.id));
        ask(store, out, record, &message)?;
    }
    for ((source, id), tag) in store.seen_questions()? {
        if !still_open.contains(&(source.clone(), id)) {
            store.unsee_question(&source, id)?;
            out.push(Payload::Close { tag });
        }
    }
    Ok(())
}

fn topic(store: &Store, out: &mut Vec<Payload>, topic: &Topic) -> Result<()> {
    let message = topic.state.message()?;
    let now = TopicNow {
        seq: topic.state.seq,
        level: message.level,
        acknowledged: topic.acknowledged,
        forgotten: topic.forgotten,
        asks: message.form.is_some(),
    };
    let seen = store.seen_topic(&topic.source, &topic.key)?;
    let lowest = store.rules()?.lowest(&topic.source, Some(&topic.key));
    let tag = topic_tag(&topic.source, &topic.key);
    match topic_change(seen, &now, lowest) {
        Change::Notify => {
            let url = format!("/topic/{}/{}", path(&topic.source), path(&topic.key));
            out.push(show(tag, &message, &topic.source, url));
        }
        Change::Close => out.push(Payload::Close { tag }),
        Change::Nothing => {}
    }
    if topic.forgotten {
        store.unsee_topic(&topic.source, &topic.key)
    } else {
        let seen = Seen {
            seq: now.seq,
            level: now.level,
            acknowledged: now.acknowledged,
        };
        store.see_topic(&topic.source, &topic.key, seen)
    }
}

fn ask(store: &Store, out: &mut Vec<Payload>, record: &Record, message: &Message) -> Result<()> {
    let (tag, url) = match &message.key {
        Some(key) => (
            topic_tag(&record.source, key),
            format!("/topic/{}/{}", path(&record.source), path(key)),
        ),
        None => (
            format!("question:{}/{}", record.source, message.id),
            format!("/question/{}/{}", path(&record.source), message.id),
        ),
    };
    let new = store.see_question(&record.source, message.id, &tag)?;
    let muted = store
        .rules()?
        .lowest(&record.source, message.key.as_deref())
        .is_none();
    if new && !muted {
        out.push(show(tag, message, &record.source, url));
    }
    Ok(())
}

fn ended(store: &Store, out: &mut Vec<Payload>, outcome: &Outcome) -> Result<()> {
    if let Some(tag) = store.unsee_question(&outcome.source, outcome.question)? {
        out.push(Payload::Close { tag });
    }
    Ok(())
}

fn show(tag: String, message: &Message, source: &str, url: String) -> Payload {
    let place = match &message.key {
        Some(key) => format!("{source} · {key}"),
        None => source.to_string(),
    };
    let (kind, category) = match (&message.form, message.level) {
        (Some(_), _) => ("Question", "question"),
        (None, Level::Error) => ("Error", "error"),
        (None, Level::Warn) => ("Warn", "warn"),
        (None, Level::Info) => ("Info", "info"),
        (None, Level::Debug) => ("Debug", "debug"),
    };
    Payload::Show {
        tag,
        title: format!("{kind} · {place}"),
        body: message.summary.clone(),
        url,
        category,
        source: Some(source.to_string()),
        key: message.key.clone(),
    }
}

fn topic_tag(source: &str, key: &str) -> String {
    format!("topic:{source}/{key}")
}

pub fn path(segment: &str) -> String {
    segment
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use psst_protocol::{Form, Item, Level};

    use super::*;
    use crate::notify::rules::Rule;

    fn record(seq: i64, source: &str, message: &Message) -> Record {
        Record {
            seq,
            source: source.into(),
            signer: source.into(),
            payload: serde_json::to_string(message).unwrap(),
            sig: String::new(),
        }
    }

    fn on(level: Level, key: Option<&str>) -> Message {
        let mut message = Message::new(level, "disk full");
        message.key = key.map(Into::into);
        message
    }

    fn asking(key: Option<&str>) -> Message {
        let mut message = on(Level::Info, key);
        message.form = Some(Form {
            items: vec![Item {
                label: "/etc/hosts".into(),
                choices: vec!["apply".into()],
            }],
            expires: None,
        });
        message
    }

    fn tags(payloads: &[Payload]) -> Vec<String> {
        payloads
            .iter()
            .map(|payload| match payload {
                Payload::Show { tag, .. } => format!("show {tag}"),
                Payload::Close { tag } => format!("close {tag}"),
            })
            .collect()
    }

    fn store() -> Store {
        Store::open(Path::new(":memory:")).unwrap()
    }

    #[test]
    fn a_keyless_message_notifies_once_from_the_lowest_level() {
        let store = store();
        let mut out = Vec::new();
        let warn = on(Level::Warn, None);
        message(&store, &mut out, &record(1, "laptop", &warn), true).unwrap();
        message(&store, &mut out, &record(1, "laptop", &warn), true).unwrap();
        let info = on(Level::Info, None);
        message(&store, &mut out, &record(2, "laptop", &info), true).unwrap();
        assert_eq!(tags(&out), [format!("show message:laptop/{}", warn.id)]);
        assert_eq!(store.cursor().unwrap(), 2);
    }

    #[test]
    fn a_question_notifies_until_it_ends_on_its_topics_notification() {
        let store = store();
        let mut out = Vec::new();
        let question = asking(Some("drift"));
        let asked = record(1, "laptop", &question);
        message(&store, &mut out, &asked, true).unwrap();
        let state = Topic {
            source: "laptop".into(),
            key: "drift".into(),
            state: asked,
            acknowledged: false,
            forgotten: false,
        };
        topic(&store, &mut out, &state).unwrap();
        let outcome = Outcome {
            source: "laptop".into(),
            question: question.id,
            time: question.time,
            end: psst_protocol::End::Dismissed,
        };
        ended(&store, &mut out, &outcome).unwrap();
        assert_eq!(
            tags(&out),
            ["show topic:laptop/drift", "close topic:laptop/drift"]
        );
    }

    #[test]
    fn catching_up_skips_questions_and_closes_what_ended_meanwhile() {
        let store = store();
        let mut out = Vec::new();
        let gone = asking(None);
        let open = asking(None);
        message(&store, &mut out, &record(1, "laptop", &gone), true).unwrap();
        out.clear();
        message(&store, &mut out, &record(2, "laptop", &open), false).unwrap();
        assert!(out.is_empty());
        questions(&store, &mut out, &[record(2, "laptop", &open)]).unwrap();
        let mut found = tags(&out);
        found.sort();
        assert_eq!(
            found,
            [
                format!("close question:laptop/{}", gone.id),
                format!("show question:laptop/{}", open.id),
            ]
        );
    }

    #[test]
    fn notification_puts_kind_and_place_in_title_and_summary_in_body() {
        let Payload::Show { title, body, .. } = show(
            "t".into(),
            &on(Level::Error, Some("disk")),
            "server",
            "/".into(),
        ) else {
            panic!("expected show");
        };
        assert_eq!(title, "Error · server · disk");
        assert_eq!(body, "disk full");

        let Payload::Show { title, body, .. } =
            show("t".into(), &asking(None), "laptop", "/".into())
        else {
            panic!("expected show");
        };
        assert_eq!(title, "Question · laptop");
        assert_eq!(body, "disk full");
    }

    #[test]
    fn muting_a_source_mutes_its_questions() {
        let store = store();
        let mut rules = Rules::default();
        rules.sources.insert("laptop".into(), Rule::Mute);
        store.set_rules(&rules).unwrap();
        let mut out = Vec::new();
        message(&store, &mut out, &record(1, "laptop", &asking(None)), true).unwrap();
        message(
            &store,
            &mut out,
            &record(2, "laptop", &on(Level::Error, None)),
            true,
        )
        .unwrap();
        assert!(out.is_empty());
    }
}
