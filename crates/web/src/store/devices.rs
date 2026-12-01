use anyhow::{Result, bail};
use jiff::SignedDuration;
use psst_protocol::random_token;
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use uuid::Uuid;
use webauthn_rs::prelude::Passkey;

use super::{Store, hash, now};

const CODE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LENGTH: usize = 8;
const PAIRING_SECONDS: i64 = 600;

pub struct Device {
    pub id: Uuid,
    pub name: String,
    pub acts: bool,
}

pub struct StoredPasskey {
    pub id: i64,
    pub passkey: Passkey,
}

#[derive(Serialize)]
pub struct DeviceRow {
    pub id: Uuid,
    pub name: String,
    pub acts: bool,
    pub added: i64,
    pub used: i64,
    pub notifies: bool,
}

pub struct Pairing {
    pub code: String,
    pub hint: String,
    pub expires: i64,
    pub approval: Option<Approval>,
}

pub struct Approval {
    pub name: String,
    pub acts: bool,
    pub approver: String,
}

impl Store {
    pub fn devices(&self) -> Result<Vec<DeviceRow>> {
        let mut query = self.db.prepare(
            "SELECT id, name, acts, added, used, subscription IS NOT NULL FROM devices ORDER BY added",
        )?;
        query
            .query_map([], |row| {
                Ok(DeviceRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    acts: row.get(2)?,
                    added: row.get(3)?,
                    used: row.get(4)?,
                    notifies: row.get(5)?,
                })
            })?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn device(&self, id: Uuid) -> Result<Option<Device>> {
        Ok(self
            .db
            .query_row(
                "SELECT id, name, acts FROM devices WHERE id = ?1",
                [id],
                |row| {
                    Ok(Device {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        acts: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn add_device(&self, device: &Device) -> Result<()> {
        self.db.execute(
            "INSERT INTO devices (id, name, acts, added, used) VALUES (?1, ?2, ?3, ?4, ?4)",
            params![device.id, device.name, device.acts, now()],
        )?;
        Ok(())
    }

    pub fn passkeys(&self) -> Result<Vec<StoredPasskey>> {
        let mut query = self.db.prepare("SELECT id, passkey FROM passkeys")?;
        query
            .query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?
            .map(|row| {
                let (id, passkey) = row?;
                Ok(StoredPasskey {
                    id,
                    passkey: serde_json::from_str(&passkey)?,
                })
            })
            .collect()
    }

    pub fn has_passkeys(&self) -> Result<bool> {
        Ok(self.db.prepare("SELECT 1 FROM passkeys")?.exists([])?)
    }

    pub fn add_passkey(&self, passkey: &Passkey) -> Result<()> {
        self.db.execute(
            "INSERT INTO passkeys (passkey, added) VALUES (?1, ?2)",
            params![serde_json::to_string(passkey)?, now()],
        )?;
        Ok(())
    }

    pub fn save_passkey(&self, stored: &StoredPasskey) -> Result<()> {
        self.db.execute(
            "UPDATE passkeys SET passkey = ?2 WHERE id = ?1",
            params![stored.id, serde_json::to_string(&stored.passkey)?],
        )?;
        Ok(())
    }

    pub fn remove_device(&self, id: Uuid) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "DELETE FROM devices WHERE id = ?1 RETURNING name",
                [id],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn name_taken(&self, name: &str) -> Result<bool> {
        Ok(self
            .db
            .prepare("SELECT 1 FROM devices WHERE name = ?1")?
            .exists([name])?)
    }

    pub fn set_subscription(&self, id: Uuid, subscription: Option<&str>) -> Result<()> {
        self.db.execute(
            "UPDATE devices SET subscription = ?2 WHERE id = ?1",
            params![id, subscription],
        )?;
        Ok(())
    }

    pub fn subscriptions(&self) -> Result<Vec<(Uuid, String)>> {
        let mut query = self
            .db
            .prepare("SELECT id, subscription FROM devices WHERE subscription IS NOT NULL")?;
        query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .map(|row| Ok(row?))
            .collect()
    }

    pub fn open_session(&self, device: Uuid) -> Result<String> {
        let token = random_token();
        self.db.execute(
            "INSERT INTO sessions (hash, device, used) VALUES (?1, ?2, ?3)",
            params![hash(&token), device, now()],
        )?;
        Ok(token)
    }

    pub fn session(&self, token: &str, length: SignedDuration) -> Result<Option<Device>> {
        let now = now();
        let oldest = now - length.as_secs();
        self.db
            .execute("DELETE FROM sessions WHERE used < ?1", [oldest])?;
        let found = self
            .db
            .query_row(
                "UPDATE sessions SET used = ?2 WHERE hash = ?1 RETURNING device",
                params![hash(token), now],
                |row| row.get::<_, Uuid>(0),
            )
            .optional()?;
        let Some(id) = found else {
            return Ok(None);
        };
        self.db.execute(
            "UPDATE devices SET used = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        self.device(id)
    }

    pub fn open_pairing(&self, hint: &str) -> Result<(String, Pairing)> {
        let now = now();
        self.db
            .execute("DELETE FROM pairings WHERE expires < ?1", [now])?;
        let token = random_token();
        let code = code()?;
        let expires = now + PAIRING_SECONDS;
        self.db.execute(
            "INSERT INTO pairings (hash, code, hint, expires) VALUES (?1, ?2, ?3, ?4)",
            params![hash(&token), code, hint, expires],
        )?;
        let pairing = Pairing {
            code,
            hint: hint.into(),
            expires,
            approval: None,
        };
        Ok((token, pairing))
    }

    pub fn pairing(&self, token: &str) -> Result<Option<Pairing>> {
        Ok(self
            .db
            .query_row(
                "SELECT code, hint, expires, name, acts, approver FROM pairings
                 WHERE hash = ?1 AND expires >= ?2",
                params![hash(token), now()],
                pairing_row,
            )
            .optional()?)
    }

    pub fn waiting_pairing(&self, code: &str) -> Result<Option<Pairing>> {
        Ok(self
            .db
            .query_row(
                "SELECT code, hint, expires, name, acts, approver FROM pairings
                 WHERE code = ?1 AND expires >= ?2 AND name IS NULL",
                params![code, now()],
                pairing_row,
            )
            .optional()?)
    }

    pub fn approve(&self, code: &str, approval: &Approval) -> Result<()> {
        if self.name_taken(&approval.name)? {
            bail!("a device is already called {:?}", approval.name);
        }
        let approved = self.db.execute(
            "UPDATE pairings SET name = ?2, acts = ?3, approver = ?4
             WHERE code = ?1 AND expires >= ?5 AND name IS NULL",
            params![code, approval.name, approval.acts, approval.approver, now()],
        )?;
        if approved == 0 {
            bail!("no device is waiting with the code {code}");
        }
        Ok(())
    }

    pub fn close_pairing(&self, token: &str) -> Result<()> {
        self.db
            .execute("DELETE FROM pairings WHERE hash = ?1", [hash(token)])?;
        Ok(())
    }
}

fn pairing_row(row: &Row) -> rusqlite::Result<Pairing> {
    let name: Option<String> = row.get(3)?;
    let approval = match name {
        Some(name) => Some(Approval {
            name,
            acts: row.get(4)?,
            approver: row.get(5)?,
        }),
        None => None,
    };
    Ok(Pairing {
        code: row.get(0)?,
        hint: row.get(1)?,
        expires: row.get(2)?,
        approval,
    })
}

fn code() -> Result<String> {
    let mut bytes = [0; CODE_LENGTH];
    getrandom::fill(&mut bytes)?;
    Ok(bytes
        .iter()
        .map(|byte| char::from(CODE_ALPHABET[usize::from(byte % 32)]))
        .collect())
}

pub fn normalize_code(typed: &str) -> String {
    typed
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

#[cfg(test)]
impl Store {
    pub(crate) fn subscribed_device(&self, subscription: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO devices (id, name, acts, added, used, subscription)
             VALUES (?1, 'phone', 0, 0, 0, ?2)",
            params![Uuid::new_v4(), subscription],
        )?;
        Ok(())
    }
}
