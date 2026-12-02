use anyhow::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use ssh_key::rand_core::{OsRng, RngCore};

use crate::{Level, Message, Signable};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Challenge {
    pub nonce: String,
}

impl Challenge {
    pub fn new() -> Self {
        Self {
            nonce: random_token(),
        }
    }
}

impl Default for Challenge {
    fn default() -> Self {
        Self::new()
    }
}

pub fn random_token() -> String {
    let mut token = [0; 32];
    OsRng.fill_bytes(&mut token);
    STANDARD.encode(token)
}

impl Signable for Challenge {
    const NAMESPACE: &'static str = "psst-view-login";
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub seq: i64,
    pub source: String,
    pub signer: String,
    pub payload: String,
    pub sig: String,
}

impl Record {
    pub fn message(&self) -> Result<Message> {
        Ok(serde_json::from_str(&self.payload)?)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Topic {
    pub source: String,
    pub key: String,
    pub state: Record,
    pub acknowledged: bool,
    pub forgotten: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub source: String,
    pub key: String,
    pub bins: Vec<Option<Level>>,
}
