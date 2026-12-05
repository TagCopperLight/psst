use std::collections::BTreeMap;

use psst_protocol::Level;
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
#[serde(deny_unknown_fields)]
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

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(level: Level, acknowledged: bool) -> Option<Seen> {
        Some(Seen {
            seq: 1,
            level,
            acknowledged,
        })
    }

    fn now(level: Level) -> TopicNow {
        TopicNow {
            seq: 2,
            level,
            acknowledged: false,
            forgotten: false,
            asks: false,
        }
    }

    const WARN: Option<Level> = Some(Level::Warn);

    #[test]
    fn a_new_topic_notifies_from_the_lowest_level() {
        assert_eq!(topic_change(None, &now(Level::Warn), WARN), Change::Notify);
        assert_eq!(topic_change(None, &now(Level::Info), WARN), Change::Nothing);
    }

    #[test]
    fn a_topic_notifies_only_when_its_level_rises() {
        let warn = seen(Level::Warn, false);
        assert_eq!(topic_change(warn, &now(Level::Warn), WARN), Change::Nothing);
        assert_eq!(topic_change(warn, &now(Level::Error), WARN), Change::Notify);
        let info = seen(Level::Info, false);
        assert_eq!(topic_change(info, &now(Level::Warn), WARN), Change::Notify);
    }

    #[test]
    fn a_woken_topic_notifies_again_and_an_acknowledged_one_closes() {
        let acknowledged = seen(Level::Error, true);
        assert_eq!(
            topic_change(acknowledged, &now(Level::Error), WARN),
            Change::Notify
        );
        let mut done = now(Level::Error);
        done.acknowledged = true;
        assert_eq!(
            topic_change(seen(Level::Error, false), &done, WARN),
            Change::Close
        );
        assert_eq!(topic_change(acknowledged, &done, WARN), Change::Nothing);
    }

    #[test]
    fn a_topic_that_recovers_closes_its_notification() {
        assert_eq!(
            topic_change(seen(Level::Error, false), &now(Level::Info), WARN),
            Change::Close
        );
        assert_eq!(
            topic_change(seen(Level::Error, true), &now(Level::Info), WARN),
            Change::Nothing
        );
        assert_eq!(
            topic_change(seen(Level::Info, false), &now(Level::Info), WARN),
            Change::Nothing
        );
        assert_eq!(
            topic_change(seen(Level::Error, false), &now(Level::Warn), WARN),
            Change::Nothing
        );
    }

    #[test]
    fn a_muted_topic_or_a_question_doesnt_notify() {
        assert_eq!(
            topic_change(None, &now(Level::Error), None),
            Change::Nothing
        );
        let mut asks = now(Level::Error);
        asks.asks = true;
        assert_eq!(topic_change(None, &asks, WARN), Change::Nothing);
    }

    #[test]
    fn a_topic_rule_wins_over_its_source_which_wins_over_the_lowest_level() {
        let mut rules = Rules::default();
        rules.sources.insert("laptop".into(), Rule::Mute);
        rules
            .topics
            .entry("laptop".into())
            .or_default()
            .insert("backup".into(), Rule::Error);
        assert_eq!(rules.lowest("laptop", Some("backup")), Some(Level::Error));
        assert_eq!(rules.lowest("laptop", Some("disk")), None);
        assert_eq!(rules.lowest("laptop", None), None);
        assert_eq!(rules.lowest("server", Some("disk")), Some(Level::Warn));
    }
}
