mod local;
mod settings;
mod state;
mod upstream;

use std::{
    fs::{DirBuilder, Permissions},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{Context, Result};
use psst_protocol::{Outcome, Signed};
use tokio::{
    net::UnixListener,
    sync::{Notify, broadcast},
};

pub use settings::Settings;
use state::State;

const OUTCOME_BUFFER: usize = 1024;

pub struct Relay {
    listener: UnixListener,
    shared: Arc<Shared>,
}

struct Shared {
    server: String,
    state: Mutex<State>,
    queued: Notify,
    outcomes: broadcast::Sender<(Outcome, Signed<Outcome>)>,
}

impl Relay {
    pub fn bind(settings: Settings) -> Result<Self> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&settings.state)
            .with_context(|| format!("creating {}", settings.state.display()))?;
        let state = State::open(&settings.state.join("relay.db"))?;
        if settings.socket.exists() {
            std::fs::remove_file(&settings.socket)
                .with_context(|| format!("removing the old {}", settings.socket.display()))?;
        }
        let listener = UnixListener::bind(&settings.socket)
            .with_context(|| format!("listening on {}", settings.socket.display()))?;
        std::fs::set_permissions(&settings.socket, Permissions::from_mode(0o666))?;
        let shared = Shared {
            server: settings.server,
            state: Mutex::new(state),
            queued: Notify::new(),
            outcomes: broadcast::channel(OUTCOME_BUFFER).0,
        };
        Ok(Self {
            listener,
            shared: Arc::new(shared),
        })
    }

    pub async fn run(self) -> Result<()> {
        let upstream = upstream::run(&self.shared);
        let accepting = async {
            loop {
                let (stream, _) = self.listener.accept().await?;
                tokio::spawn(local::serve(self.shared.clone(), stream));
            }
        };
        tokio::select! {
            never = upstream => match never {},
            accepted = accepting => accepted,
        }
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .expect("a thread panicked while holding the relay state")
    }

    fn publish(&self, outcome: Outcome, signed: Signed<Outcome>) {
        if self.outcomes.receiver_count() > 0 {
            self.outcomes
                .send((outcome, signed))
                .expect("the outcomes have a receiver");
        }
    }
}
