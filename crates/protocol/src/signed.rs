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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Level;
    use ssh_key::{Algorithm, rand_core::OsRng};

    fn key() -> PrivateKey {
        PrivateKey::random(&mut OsRng, Algorithm::Ed25519).unwrap()
    }

    #[test]
    fn opens_what_it_signed() {
        let key = key();
        let message = Message::new(Level::Warn, "disk almost full");
        let signed = Signed::sign("laptop", &key, &message).unwrap();
        assert_eq!(signed.open(key.public_key()).unwrap(), message);
    }

    #[test]
    fn refuses_a_changed_payload() {
        let key = key();
        let mut signed = Signed::sign("laptop", &key, &Message::new(Level::Info, "ok")).unwrap();
        signed.payload = signed.payload.replace("info", "error");
        let error = signed.open(key.public_key()).unwrap_err();
        assert_eq!(error.to_string(), "bad signature");
    }

    #[test]
    fn refuses_another_key() {
        let signed = Signed::sign("laptop", &key(), &Message::new(Level::Info, "ok")).unwrap();
        assert!(signed.open(key().public_key()).is_err());
    }
}
