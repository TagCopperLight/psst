use std::{os::unix::fs::OpenOptionsExt, path::Path};

use anyhow::{Context, Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{StatusCode, header::HeaderValue};
use serde::{Deserialize, Serialize};
use web_push_native::{
    WebPushBuilder,
    jwt_simple::algorithms::{ECDSAP256PublicKeyLike, ES256KeyPair},
};

const KEEP_SECONDS: u32 = 4 * 24 * 3600;

pub struct Pusher {
    key: ES256KeyPair,
    public: String,
    contact: String,
    http: reqwest::Client,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Payload {
    Show {
        tag: String,
        title: String,
        body: String,
        url: String,
        category: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    Close {
        tag: String,
    },
}

pub enum Sent {
    Delivered,
    Skipped,
    Gone,
}

impl Pusher {
    pub fn open(data: &Path, contact: &str) -> Result<Self> {
        let path = data.join("vapid.pem");
        let key = if path.exists() {
            let pem = std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            ES256KeyPair::from_pem(&pem)?
        } else {
            let key = ES256KeyPair::generate();
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .with_context(|| format!("creating {}", path.display()))?;
            std::io::Write::write_all(&mut file, key.to_pem()?.as_bytes())?;
            key
        };
        let public = URL_SAFE_NO_PAD.encode(key.public_key().public_key().to_bytes_uncompressed());
        Ok(Self {
            key,
            public,
            contact: contact.into(),
            http: reqwest::Client::new(),
        })
    }

    pub fn public_key(&self) -> &str {
        &self.public
    }

    pub async fn send(&self, subscription: &str, payload: &Payload) -> Result<Sent> {
        let Endpoint { endpoint } = serde_json::from_str(subscription)?;
        let apple = endpoint
            .host_str()
            .is_some_and(|host| host.ends_with(".push.apple.com"));
        if apple && matches!(payload, Payload::Close { .. }) {
            return Ok(Sent::Skipped);
        }
        let builder: WebPushBuilder = serde_json::from_str(subscription)?;
        let request = builder
            .with_vapid(&self.key, &self.contact)
            .build(serde_json::to_vec(payload)?)?;
        let (mut parts, body) = request.into_parts();
        let urgency = match payload {
            Payload::Show { .. } => "high",
            Payload::Close { .. } => "low",
        };
        parts
            .headers
            .insert("urgency", HeaderValue::from_static(urgency));
        parts.headers.insert("ttl", KEEP_SECONDS.into());
        let response = self
            .http
            .post(parts.uri.to_string())
            .headers(parts.headers)
            .body(body)
            .send()
            .await?;
        match response.status() {
            StatusCode::NOT_FOUND | StatusCode::GONE => Ok(Sent::Gone),
            status if status.is_success() => Ok(Sent::Delivered),
            status => bail!(
                "the push service answered {status}: {}",
                response.text().await?
            ),
        }
    }
}

#[derive(Deserialize)]
struct Endpoint {
    endpoint: reqwest::Url,
}
