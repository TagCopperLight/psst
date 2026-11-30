use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::Form;

#[derive(
    Serialize,
    Deserialize,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    strum::Display,
    strum::EnumString,
    strum::IntoStaticStr,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub id: Uuid,
    pub time: Timestamp,
    pub level: Level,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Form>,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Body>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Body {
    #[serde(rename = "type")]
    pub media_type: String,
    #[serde(serialize_with = "to_base64", deserialize_with = "from_base64")]
    pub data: Vec<u8>,
}

impl Message {
    pub fn new(level: Level, summary: impl Into<String>) -> Self {
        Self {
            id: Uuid::now_v7(),
            time: Timestamp::now(),
            level,
            key: None,
            due: None,
            form: None,
            summary: summary.into(),
            body: None,
        }
    }

    pub fn check(&self) -> Result<()> {
        ensure!(!self.summary.trim().is_empty(), "the summary is empty");
        ensure!(
            !self.summary.contains('\n'),
            "the summary has more than one line"
        );
        if let Some(key) = &self.key {
            ensure!(!key.is_empty(), "the key is empty");
        }
        if let Some(form) = &self.form {
            form.check()?;
        }
        if let Some(body) = &self.body {
            ensure!(!body.media_type.is_empty(), "the body has no type");
        }
        Ok(())
    }
}

fn to_base64<S: Serializer>(data: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&STANDARD.encode(data))
}

fn from_base64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(deserializer)?;
    STANDARD.decode(text).map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_refuses_a_summary_on_two_lines() {
        let message = Message::new(Level::Info, "one\ntwo");
        assert!(message.check().is_err());
    }

    #[test]
    fn body_travels_as_base64() {
        let mut message = Message::new(Level::Info, "diff");
        message.body = Some(Body {
            media_type: "image/png".into(),
            data: vec![0, 159, 255],
        });
        let json = serde_json::to_string(&message).unwrap();
        assert!(json.contains(r#""data":"AJ//""#));
        assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), message);
    }

    #[test]
    fn unknown_fields_are_refused() {
        let message = Message::new(Level::Info, "hello");
        let mut json: serde_json::Value = serde_json::to_value(&message).unwrap();
        json["colour"] = "red".into();
        assert!(serde_json::from_value::<Message>(json).is_err());
    }
}
