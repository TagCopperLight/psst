use std::{
    collections::HashMap,
    hash::Hash,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use psst_protocol::{Level, Message, own_key};
use tokio::sync::{Notify, broadcast};
use uuid::Uuid;
use webauthn_rs::{
    Webauthn, WebauthnBuilder,
    prelude::{PasskeyAuthentication, PasskeyRegistration},
};

use crate::{
    notify::Notifier,
    push::Pusher,
    settings::Settings,
    store::{Store, lock},
    upstream::{Server, Upstream, send_outbox},
};

const CEREMONY_LIFETIME: Duration = Duration::from_secs(300);

pub struct App {
    pub settings: Settings,
    pub store: Arc<Mutex<Store>>,
    pub upstream: Upstream,
    pub pusher: Arc<Pusher>,
    pub webauthn: Webauthn,
    pub logins: Ceremonies<Uuid, PasskeyAuthentication>,
    pub confirms: Ceremonies<Uuid, PasskeyAuthentication>,
    pub registrations: Ceremonies<String, PasskeyRegistration>,
    pub pair_logins: Ceremonies<String, PasskeyAuthentication>,
    pub removed: broadcast::Sender<Uuid>,
    posted: Arc<Notify>,
}

impl App {
    pub fn start(settings: Settings) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&settings.data)
            .with_context(|| format!("creating {}", settings.data.display()))?;
        let store = Arc::new(Mutex::new(open_store(&settings)?));
        let pusher = Arc::new(Pusher::open(&settings.data, settings.origin.as_str())?);
        let key = own_key(&settings.data.join("web.key"))?;
        eprintln!("psst-web key: {}", key.public_key().to_openssh()?);
        let server = Arc::new(Server {
            address: settings.server.clone(),
            name: settings.name.clone(),
            key,
        });
        let upstream =
            Upstream::start(server.clone(), Notifier::new(store.clone(), pusher.clone()));
        let posted = Arc::new(Notify::new());
        tokio::spawn(send_outbox(server, store.clone(), posted.clone()));
        let host = settings
            .origin
            .host_str()
            .context("the origin has no host")?;
        let webauthn = WebauthnBuilder::new(host, &settings.origin)?
            .rp_name("psst")
            .build()?;
        Ok(Arc::new(Self {
            settings,
            store,
            upstream,
            pusher,
            webauthn,
            logins: Ceremonies::default(),
            confirms: Ceremonies::default(),
            registrations: Ceremonies::default(),
            pair_logins: Ceremonies::default(),
            removed: broadcast::channel(16).0,
            posted,
        }))
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        lock(&self.store)
    }

    pub fn report(&self, level: Level, key: Option<String>, summary: String) -> Result<()> {
        let mut message = Message::new(level, summary);
        message.key = key;
        self.store().post(&message)?;
        self.posted.notify_one();
        Ok(())
    }
}

pub fn open_store(settings: &Settings) -> Result<Store> {
    Store::open(&settings.data.join("web.db"))
}

pub struct Ceremonies<K, V>(Mutex<HashMap<K, (V, Instant)>>);

impl<K, V> Default for Ceremonies<K, V> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}

impl<K: Eq + Hash, V> Ceremonies<K, V> {
    pub fn start(&self, key: K, value: V) {
        let mut open = self.lock();
        open.retain(|_, (_, started)| started.elapsed() < CEREMONY_LIFETIME);
        open.insert(key, (value, Instant::now()));
    }

    pub fn finish(&self, key: &K) -> Option<V> {
        let (value, started) = self.lock().remove(key)?;
        (started.elapsed() < CEREMONY_LIFETIME).then_some(value)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<K, (V, Instant)>> {
        self.0
            .lock()
            .expect("a thread panicked while holding the ceremonies")
    }
}
