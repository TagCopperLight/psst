use std::collections::BTreeMap;

use psst_protocol::{Level, Message};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Rule {
    Mute,
    Debug,
    Info,
    Warn,
    Error,
}

impl Rule {
    fn lowest(self) -> Option<Level> {
        match self {
            Rule::Mute => None,
            Rule::Debug => Some(Level::Debug),
            Rule::Info => Some(Level::Info),
            Rule::Warn => Some(Level::Warn),
            Rule::Error => Some(Level::Error),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Rules {
    pub lowest: Level,
    pub sources: BTreeMap<String, Rule>,
    pub topics: BTreeMap<String, BTreeMap<String, Rule>>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            lowest: Level::Warn,
            sources: BTreeMap::new(),
            topics: BTreeMap::new(),
        }
    }
}

impl Rules {
    pub fn lowest(&self, source: &str, key: Option<&str>) -> Option<Level> {
        let topic = key.and_then(|key| self.topics.get(source)?.get(key));
        match topic.or(self.sources.get(source)) {
            Some(rule) => rule.lowest(),
            None => Some(self.lowest),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub seq: i64,
    pub level: Level,
    pub acknowledged: bool,
}

#[derive(Debug, PartialEq)]
pub enum Change {
    Notify,
    Close,
    Nothing,
}

pub struct TopicNow {
    pub seq: i64,
    pub level: Level,
    pub acknowledged: bool,
    pub forgotten: bool,
    pub asks: bool,
}

pub fn topic_change(seen: Option<Seen>, now: &TopicNow, lowest: Option<Level>) -> Change {
    if now.forgotten || (now.acknowledged && seen.is_some_and(|seen| !seen.acknowledged)) {
        return match seen {
            Some(_) => Change::Close,
            None => Change::Nothing,
        };
    }
    if now.acknowledged || now.asks || seen.is_some_and(|seen| seen.seq == now.seq) {
        return Change::Nothing;
    }
    let loud = lowest.is_some_and(|lowest| now.level >= lowest);
    let wakes = seen.is_none_or(|seen| seen.acknowledged || now.level > seen.level);
    let was_loud = seen.is_some_and(|seen| {
        !seen.acknowledged && lowest.is_some_and(|lowest| seen.level >= lowest)
    });
    if loud && wakes {
        Change::Notify
    } else if !loud && was_loud {
        Change::Close
    } else {
        Change::Nothing
    }
}

pub fn format_notification(message: &Message, source: &str) -> (String, String) {
    let place = match &message.key {
        Some(key) => format!("{source} · {key}"),
        None => source.to_string(),
    };
    let kind = match (&message.form, message.level) {
        (Some(_), _) => "Question",
        (None, Level::Error) => "Error",
        (None, Level::Warn) => "Warn",
        (None, Level::Info) => "Info",
        (None, Level::Debug) => "Debug",
    };
    (format!("{kind} · {place}"), message.summary.clone())
}

pub fn urgency(message: &Message) -> u8 {
    if message.form.is_some() {
        return 2;
    }
    match message.level {
        Level::Debug | Level::Info => 0,
        Level::Warn => 1,
        Level::Error => 2,
    }
}

pub fn encode_segment(segment: &str) -> String {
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
    use psst_protocol::{Form, Item};

    use super::*;

    fn message(level: Level, key: Option<&str>, asks: bool) -> Message {
        let mut msg = Message::new(level, "disk full");
        msg.key = key.map(Into::into);
        if asks {
            msg.form = Some(Form {
                items: vec![Item {
                    label: "/etc/hosts".into(),
                    choices: vec!["apply".into()],
                }],
                expires: None,
            });
        }
        msg
    }

    #[test]
    fn formats_title_and_body() {
        assert_eq!(
            format_notification(&message(Level::Error, Some("disk/root"), false), "server"),
            ("Error · server · disk/root".into(), "disk full".into())
        );
        assert_eq!(
            format_notification(&message(Level::Info, None, true), "laptop"),
            ("Question · laptop".into(), "disk full".into())
        );
    }

    #[test]
    fn maps_urgency_by_kind_and_level() {
        assert_eq!(urgency(&message(Level::Debug, None, false)), 0);
        assert_eq!(urgency(&message(Level::Info, None, false)), 0);
        assert_eq!(urgency(&message(Level::Warn, None, false)), 1);
        assert_eq!(urgency(&message(Level::Error, None, false)), 2);
        assert_eq!(urgency(&message(Level::Info, None, true)), 2);
    }

    #[test]
    fn topic_change_tracks_escalation_and_acknowledgement() {
        let seen = Some(Seen {
            seq: 1,
            level: Level::Warn,
            acknowledged: false,
        });
        let escalated = TopicNow {
            seq: 2,
            level: Level::Error,
            acknowledged: false,
            forgotten: false,
            asks: false,
        };
        assert_eq!(
            topic_change(seen, &escalated, Some(Level::Warn)),
            Change::Notify
        );
        let acked = TopicNow {
            acknowledged: true,
            ..escalated
        };
        assert_eq!(topic_change(seen, &acked, Some(Level::Warn)), Change::Close);
    }
}
