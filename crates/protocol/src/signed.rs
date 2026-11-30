use std::marker::PhantomData;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use ssh_key::{HashAlg, PrivateKey, PublicKey, SshSig};
use uuid::Uuid;

use crate::Message;

pub trait Signable: Serialize + DeserializeOwned {
    const NAMESPACE: &'static str;
}

impl Signable for Message {
    const NAMESPACE: &'static str = "psst-message";
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(bound = "", deny_unknown_fields)]
pub struct Signed<T> {
    pub signer: String,
    pub payload: String,
    pub sig: String,
    #[serde(skip)]
    kind: PhantomData<T>,
}

impl<T: Signable> Signed<T> {
    pub fn from_parts(signer: &str, payload: String, sig: String) -> Self {
        Self {
            signer: signer.into(),
            payload,
            sig,
            kind: PhantomData,
        }
    }

    pub fn sign(signer: &str, key: &PrivateKey, value: &T) -> Result<Self> {
        let payload = serde_json::to_string(value)?;
        let sig = key.sign(T::NAMESPACE, HashAlg::Sha512, payload.as_bytes())?;
        Ok(Self {
            signer: signer.into(),
            payload,
            sig: sig.to_string(),
            kind: PhantomData,
        })
    }

    pub fn peek(&self) -> Result<T> {
        serde_json::from_str(&self.payload).context("unreadable payload")
    }

    pub fn peek_uuid(&self, field: &str) -> Result<Uuid> {
        let value: serde_json::Value =
            serde_json::from_str(&self.payload).context("unreadable payload")?;
        let text = value[field]
            .as_str()
            .with_context(|| format!("a payload without {field}"))?;
        Ok(text.parse()?)
    }

    pub fn open(&self, key: &PublicKey) -> Result<T> {
        let sig: SshSig = self.sig.parse().context("unreadable signature")?;
        key.verify(T::NAMESPACE, self.payload.as_bytes(), &sig)
            .context("bad signature")?;
        serde_json::from_str(&self.payload).context("unreadable payload")
    }
}
