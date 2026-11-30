use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Message, Signed};

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceFrame {
    Message(Signed<Message>),
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ServerFrame {
    Received {
        signer: String,
        id: Uuid,
    },
    Refused {
        signer: String,
        id: Uuid,
        reason: String,
    },
}
