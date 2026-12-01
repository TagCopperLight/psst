mod devices;
mod seen;

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
};

use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::Timestamp;
use psst_protocol::Message;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub use devices::{Approval, Device, normalize_code};

use crate::notify::Rules;

const SCHEMA: &str = include_str!("schema.sql");
const MIGRATIONS: [&str; 1] = [
    "INSERT INTO passkeys (passkey, added) SELECT passkey, added FROM devices;
     ALTER TABLE devices DROP COLUMN passkey;",
];

pub struct Store {
    db: Connection,
}

impl Store {
    pub fn check(&self) -> Result<()> {
        self.db
            .prepare("SELECT 1 FROM sqlite_schema LIMIT 1")?
            .exists([])?;
        Ok(())
    }

    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        migrate(&db)?;
        Ok(Self { db })
    }

    pub fn rules(&self) -> Result<Rules> {
        let saved: Option<String> = self
            .db
            .query_row("SELECT rules FROM rules", [], |row| row.get(0))
            .optional()?;
        Ok(match saved {
            Some(text) => serde_json::from_str(&text)?,
            None => Rules::default(),
        })
    }

    pub fn set_rules(&self, rules: &Rules) -> Result<()> {
        self.db.execute(
            "INSERT INTO rules (id, rules) VALUES (0, ?1)
             ON CONFLICT (id) DO UPDATE SET rules = excluded.rules",
            [serde_json::to_string(rules)?],
        )?;
        Ok(())
    }

    pub fn post(&self, message: &Message) -> Result<()> {
        self.db.execute(
            "INSERT INTO outbox (id, message) VALUES (?1, ?2)",
            params![message.id.to_string(), serde_json::to_string(message)?],
        )?;
        Ok(())
    }

    pub fn outbox(&self) -> Result<Vec<Message>> {
        let mut query = self
            .db
            .prepare("SELECT message FROM outbox ORDER BY rowid")?;
        query
            .query_map([], |row| row.get::<_, String>(0))?
            .map(|text| Ok(serde_json::from_str(&text?)?))
            .collect()
    }

    pub fn sent(&self, id: Uuid) -> Result<()> {
        self.db
            .execute("DELETE FROM outbox WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }
}

fn migrate(db: &Connection) -> Result<()> {
    let fresh = !db
        .prepare("SELECT 1 FROM sqlite_schema WHERE name = 'devices'")?
        .exists([])?;
    db.execute_batch(SCHEMA)?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if !fresh {
        for migration in &MIGRATIONS[usize::try_from(version)?..] {
            db.execute_batch(migration)?;
        }
    }
    db.execute_batch(&format!("PRAGMA user_version = {}", MIGRATIONS.len()))?;
    Ok(())
}

pub fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    store
        .lock()
        .expect("a thread panicked while holding the store")
}

pub fn hash(secret: &str) -> String {
    STANDARD.encode(Sha256::digest(secret.as_bytes()))
}

fn now() -> i64 {
    Timestamp::now().as_second()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_database_keeps_its_devices_passkeys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("web.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            &SCHEMA
                .replace(
                    "    acts INTEGER NOT NULL,\n",
                    "    acts INTEGER NOT NULL,\n    passkey TEXT NOT NULL,\n",
                )
                .replace(
                    "CREATE TABLE IF NOT EXISTS passkeys",
                    "CREATE TABLE IF NOT EXISTS unused",
                ),
        )
        .unwrap();
        old.execute(
            "INSERT INTO devices (id, name, acts, passkey, added, used) VALUES (?1, 'laptop', 1, '{\"kept\":true}', 5, 5)",
            [Uuid::new_v4()],
        )
        .unwrap();
        drop(old);
        let store = Store::open(&path).unwrap();
        let kept: String = store
            .db
            .query_row("SELECT passkey FROM passkeys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, "{\"kept\":true}");
        assert_eq!(store.devices().unwrap()[0].name, "laptop");
    }
}
