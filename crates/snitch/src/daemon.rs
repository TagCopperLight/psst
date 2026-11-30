use std::{
    collections::{HashMap, HashSet},
    convert::Infallible,
    fs::{DirBuilder, Permissions},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::PathBuf,
    process::{ExitStatus, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use jiff::Timestamp;
use psst_protocol::{Level, Message, Outcome, SourceDown, random_token, read_key};
use tokio::{
    io::{AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    process::Command as Process,
    sync::{mpsc, oneshot},
    time::sleep,
};
use uuid::Uuid;

use crate::{
    command::{Command, Request, Response, SECRET, SOCKET, read_line, write_line},
    schedule::next_run,
    settings::{Script, Settings},
    state::State,
    upstream::{Up, Upstream},
};

const RESTART_DELAY: Duration = Duration::from_secs(5);
const QUEUE: usize = 64;

struct Daemon {
    socket: PathBuf,
    scripts: HashMap<String, Script>,
    state: Mutex<State>,
    runs: Mutex<HashMap<String, String>>,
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
        .mode(0o700)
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
        scripts: settings
            .scripts
            .iter()
            .map(|s| (s.name.clone(), s.clone()))
            .collect(),
        state: Mutex::new(state),
        runs: Mutex::default(),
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
    async fn schedule(self: Arc<Self>, script: Script) -> Infallible {
        let Some(when) = &script.when else {
            loop {
                self.run_script(&script, &script.run, None).await;
                sleep(RESTART_DELAY).await;
            }
        };
        loop {
            if let Err(error) = self.wait_for_next_run(&script.name, when).await {
                self.report(format!("Can't schedule {:?}: {error:#}", script.name))
                    .await;
                sleep(RESTART_DELAY).await;
                continue;
            }
            self.run_script(&script, &script.run, None).await;
        }
    }

    async fn wait_for_next_run(&self, name: &str, when: &str) -> Result<()> {
        let last = self.state().last_run(name)?;
        let last = match last {
            Some(last) => last,
            None => {
                let now = Timestamp::now();
                self.state().set_last_run(name, now)?;
                now
            }
        };
        let next = next_run(when, last).await?;
        let wait = Duration::try_from(next.duration_since(Timestamp::now())).unwrap_or_default();
        sleep(wait).await;
        self.state().set_last_run(name, Timestamp::now())
    }

    async fn run_script(&self, script: &Script, command: &str, stdin: Option<Vec<u8>>) {
        match self.run(script, command, stdin).await {
            Ok(status) if status.success() => {}
            Ok(status) => {
                self.report(format!("{:?} ended with {status}", script.name))
                    .await
            }
            Err(error) => {
                self.report(format!("Can't run {:?}: {error:#}", script.name))
                    .await
            }
        }
    }

    async fn run(
        &self,
        script: &Script,
        command: &str,
        stdin: Option<Vec<u8>>,
    ) -> Result<ExitStatus> {
        let secret = random_token();
        let mut process = as_user(&script.user, command)?;
        process
            .env(SECRET, &secret)
            .env(SOCKET, &self.socket)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .kill_on_drop(true);
        self.runs().insert(secret.clone(), script.name.clone());
        let ran = async {
            let mut child = process.spawn()?;
            if let Some(input) = stdin {
                let mut pipe = child.stdin.take().context("no stdin")?;
                pipe.write_all(&input).await?;
            }
            Ok(child.wait().await?)
        }
        .await;
        self.runs().remove(&secret);
        ran
    }

    async fn report(&self, summary: String) {
        eprintln!("snitch: {summary}");
        if let Err(error) = self.send(Message::new(Level::Warn, summary)).await {
            eprintln!("snitch: could not report it: {error:#}");
        }
    }

    async fn send(&self, message: Message) -> Result<SourceDown> {
        let (reply, receive) = oneshot::channel();
        self.up.send(Up::Send(message, reply)).await?;
        receive.await?
    }

    async fn answer_call(self: Arc<Self>, stream: UnixStream) -> Result<()> {
        let (read, mut write) = stream.into_split();
        let request: Request = read_line(&mut BufReader::new(read)).await?;
        let response = match self.call(request).await {
            Ok(Call::Done(response)) => response,
            Ok(Call::Waiting(question, receive)) => {
                let outcome = receive.await?;
                let answered = Response::Answered {
                    outcome: outcome.clone(),
                };
                match write_line(&mut write, &answered).await {
                    Ok(()) => self.finish(question).await,
                    Err(error) => {
                        eprintln!("snitch: the waiting script left: {error:#}");
                        self.handle(outcome).await
                    }
                }
                return Ok(());
            }
            Err(error) => Response::Failed {
                reason: format!("{error:#}"),
            },
        };
        write_line(&mut write, &response).await
    }

    async fn call(&self, request: Request) -> Result<Call> {
        let script = self
            .runs()
            .get(&request.secret)
            .cloned()
            .context("only the scripts the snitch starts can speak through it")?;
        match request.command {
            Command::Send { mut message } => {
                ensure!(message.form.is_none(), "a question goes through ask");
                message.key = message.key.map(|key| format!("{script}/{key}"));
                self.sent(message).await.map(Call::Done)
            }
            Command::Ask { mut message, wait } => {
                ensure!(message.form.is_some(), "a question needs a form");
                message.key = Some(match message.key {
                    Some(key) => format!("{script}/{key}"),
                    None => script.clone(),
                });
                self.state().add_question(message.id, &script)?;
                let question = message.id;
                let waiting = wait.then(|| {
                    let (send, receive) = oneshot::channel();
                    self.waiters().insert(question, send);
                    receive
                });
                let sent = self.sent(message).await?;
                Ok(match waiting {
                    Some(receive) => Call::Waiting(question, receive),
                    None => Call::Done(sent),
                })
            }
        }
    }

    async fn sent(&self, message: Message) -> Result<Response> {
        message.check()?;
        match self.send(message).await? {
            SourceDown::Received { .. } | SourceDown::Queued { .. } => Ok(Response::Sent),
            SourceDown::Refused { reason, .. } => bail!(reason),
            other => Err(anyhow!("unexpected reply {other:?}")),
        }
    }

    fn dispatch(self: Arc<Self>, outcome: Outcome) {
        if !self.handling().insert(outcome.question) {
            return;
        }
        let waiter = self.waiters().remove(&outcome.question);
        let outcome = match waiter {
            Some(waiter) => match waiter.send(outcome) {
                Ok(()) => return,
                Err(outcome) => outcome,
            },
            None => outcome,
        };
        tokio::spawn(async move { self.handle(outcome).await });
    }

    async fn handle(&self, outcome: Outcome) {
        let script = match self.state().question_script(outcome.question) {
            Ok(script) => script.and_then(|name| self.scripts.get(&name).cloned()),
            Err(error) => {
                eprintln!("snitch: {error:#}");
                None
            }
        };
        if let Some(script) = script
            && let Some(answer) = &script.answer
        {
            match serde_json::to_vec(&outcome) {
                Ok(input) => self.run_script(&script, answer, Some(input)).await,
                Err(error) => eprintln!("snitch: {error:#}"),
            }
        }
        self.finish(outcome.question).await;
    }

    async fn finish(&self, question: Uuid) {
        let confirmed = async {
            let (reply, receive) = oneshot::channel();
            self.up.send(Up::Confirm(question, reply)).await?;
            receive.await??;
            self.state().drop_question(question)
        }
        .await;
        if let Err(error) = confirmed {
            eprintln!("snitch: could not confirm {question}: {error:#}");
        }
        self.handling().remove(&question);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn runs(&self) -> MutexGuard<'_, HashMap<String, String>> {
        lock(&self.runs)
    }

    fn waiters(&self) -> MutexGuard<'_, HashMap<Uuid, oneshot::Sender<Outcome>>> {
        lock(&self.waiters)
    }

    fn handling(&self) -> MutexGuard<'_, HashSet<Uuid>> {
        lock(&self.handling)
    }
}

enum Call {
    Done(Response),
    Waiting(Uuid, oneshot::Receiver<Outcome>),
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .expect("a thread panicked while holding the snitch's state")
}

fn as_user(user: &str, command: &str) -> Result<Process> {
    let current = nix::unistd::User::from_uid(nix::unistd::getuid())?
        .context("the snitch's own user has no name")?;
    if current.name == user {
        let mut process = Process::new("sh");
        process.arg("-c").arg(command);
        return Ok(process);
    }
    let account =
        nix::unistd::User::from_name(user)?.with_context(|| format!("no user {user:?}"))?;
    let mut process = Process::new("setpriv");
    process
        .arg(format!("--reuid={}", account.uid))
        .arg(format!("--regid={}", account.gid))
        .arg("--init-groups")
        .args(["--", "sh", "-c", command])
        .env("HOME", &account.dir)
        .env("USER", &account.name)
        .env("LOGNAME", &account.name);
    Ok(process)
}
