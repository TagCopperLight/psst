mod calls;
mod outcomes;
mod runs;

use std::{
    collections::{HashMap, HashSet},
    fs::{DirBuilder, Permissions},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{Context, Result};
use jiff::Timestamp;
use psst_protocol::{Outcome, read_key};
use tokio::{
    net::UnixListener,
    sync::{mpsc, oneshot},
};
use uuid::Uuid;

use crate::{
    schedule::next_run,
    settings::{Script, Settings},
    state::State,
    upstream::{Up, Upstream},
};

const QUEUE: usize = 64;

struct Daemon {
    socket: PathBuf,
    script_states: PathBuf,
    scripts: HashMap<String, Script>,
    state: Mutex<State>,
    runs: Mutex<HashMap<String, String>>,
    failing: Mutex<HashSet<String>>,
    waiters: Mutex<HashMap<Uuid, oneshot::Sender<Outcome>>>,
    handling: Mutex<HashSet<Uuid>>,
    up: mpsc::Sender<Up>,
}

pub async fn serve(settings: Settings) -> Result<()> {
    for script in &settings.scripts {
        if let Some(when) = &script.when {
            next_run(when, Timestamp::now())
                .await
                .with_context(|| format!("script {:?}", script.name))?;
        }
    }
    DirBuilder::new()
        .recursive(true)
        .mode(0o711)
        .create(&settings.state)
        .with_context(|| format!("creating {}", settings.state.display()))?;
    let state = State::open(&settings.state.join("snitch.db"))?;
    let key = read_key(&settings.key)?;
    if settings.socket.exists() {
        std::fs::remove_file(&settings.socket)?;
    }
    let listener = UnixListener::bind(&settings.socket)
        .with_context(|| format!("listening on {}", settings.socket.display()))?;
    std::fs::set_permissions(&settings.socket, Permissions::from_mode(0o666))?;

    let (up, up_rx) = mpsc::channel(QUEUE);
    let (outcomes, mut outcomes_rx) = mpsc::channel(QUEUE);
    let upstream = Upstream {
        address: settings.server,
        name: settings.name,
        key,
        server_key: settings.server_key,
    };
    tokio::spawn(upstream.run(up_rx, outcomes));
    let daemon = Arc::new(Daemon {
        socket: settings.socket,
        script_states: settings.state.join("scripts"),
        scripts: settings
            .scripts
            .iter()
            .map(|s| (s.name.clone(), s.clone()))
            .collect(),
        state: Mutex::new(state),
        runs: Mutex::default(),
        failing: Mutex::default(),
        waiters: Mutex::default(),
        handling: Mutex::default(),
        up,
    });
    for script in settings.scripts {
        tokio::spawn(daemon.clone().schedule(script));
    }
    let dispatcher = daemon.clone();
    tokio::spawn(async move {
        while let Some(outcome) = outcomes_rx.recv().await {
            dispatcher.clone().dispatch(outcome);
        }
    });
    loop {
        let (stream, _) = listener.accept().await?;
        let daemon = daemon.clone();
        tokio::spawn(async move {
            if let Err(error) = daemon.answer_call(stream).await {
                eprintln!("snitch: a call failed: {error:#}");
            }
        });
    }
}

impl Daemon {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn runs(&self) -> MutexGuard<'_, HashMap<String, String>> {
        lock(&self.runs)
    }

    fn failing(&self) -> MutexGuard<'_, HashSet<String>> {
        lock(&self.failing)
    }

    fn waiters(&self) -> MutexGuard<'_, HashMap<Uuid, oneshot::Sender<Outcome>>> {
        lock(&self.waiters)
    }

    fn handling(&self) -> MutexGuard<'_, HashSet<Uuid>> {
        lock(&self.handling)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .expect("a thread panicked while holding the snitch's state")
}
