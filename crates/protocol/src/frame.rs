use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Activity, Challenge, Confirmation, Level, Message, Outcome, Record, Signed, Topic};

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceUp {
    Message(Signed<Message>),
    Subscribe { sources: Vec<String> },
    Confirm(Signed<Confirmation>),
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceDown {
    Received {
        signer: String,
        id: Uuid,
    },
    Refused {
        signer: String,
        id: Uuid,
        reason: String,
    },
    Queued {
        signer: String,
        id: Uuid,
    },
    Confirmed {
        signer: String,
        question: Uuid,
    },
    Unconfirmed {
        signer: String,
        question: Uuid,
        reason: String,
    },
    Outcome(Signed<Outcome>),
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ViewUp {
    Login(Signed<Challenge>),
    Request { id: u64, request: Request },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ViewDown {
    Challenge(Challenge),
    Welcome,
    Reply { id: u64, reply: Reply },
    Event { event: Event },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Topics,
    Questions,
    History {
        source: Option<String>,
        key: Option<String>,
        level: Option<Level>,
        text: Option<String>,
        before: Option<Timestamp>,
        limit: u32,
    },
    Received {
        after: i64,
        limit: u32,
    },
    Activity {
        since: Timestamp,
        until: Timestamp,
        bins: u32,
    },
    Acknowledge {
        source: String,
        key: String,
    },
    Unacknowledge {
        source: String,
        key: String,
    },
    Forget {
        source: String,
        key: String,
    },
    Answer {
        source: String,
        question: Uuid,
        choices: Vec<String>,
    },
    Dismiss {
        source: String,
        question: Uuid,
    },
}

impl Request {
    pub fn acts(&self) -> bool {
        match self {
            Request::Topics
            | Request::Questions
            | Request::History { .. }
            | Request::Received { .. }
            | Request::Activity { .. } => false,
            Request::Acknowledge { .. }
            | Request::Unacknowledge { .. }
            | Request::Forget { .. }
            | Request::Answer { .. }
            | Request::Dismiss { .. } => true,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Topics { topics: Vec<Topic> },
    Messages { messages: Vec<Record> },
    Activity { topics: Vec<Activity> },
    Done,
    Failed { reason: String },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Message(Record),
    Topic(Topic),
    Outcome(Outcome),
}
