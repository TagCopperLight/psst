use std::{
    collections::VecDeque,
    convert::Infallible,
    fs::DirBuilder,
    os::unix::fs::{DirBuilderExt, chown},
    os::unix::process::ExitStatusExt,
    path::PathBuf,
    process::{ExitStatus, Stdio},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use jiff::Timestamp;
use psst_protocol::{Body, Level, Message, SourceDown, random_token};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command as Process,
    sync::oneshot,
    time::sleep,
};

use nix::unistd::User;

use super::Daemon;
use crate::{
    command::{SECRET, SOCKET, STATE},
    schedule::next_run,
    settings::Script,
    upstream::Up,
};

const RESTART_DELAY: Duration = Duration::from_secs(5);
const RECOVERY_DELAY: Duration = Duration::from_secs(30);
const MAX_STDERR: usize = 16 * 1024;
const RUNS_AGAIN: &str = "The script runs again";

impl Daemon {
    pub(super) async fn schedule(self: Arc<Self>, script: Script) -> Infallible {
        let Some(when) = &script.when else {
            loop {
                self.run_script(&script, &script.run, None).await;
                sleep(RESTART_DELAY).await;
            }
        };
        loop {
            if let Err(error) = self.wait_for_next_run(&script.name, when).await {
                self.fail(
                    &script.name,
                    format!("Can't schedule the script: {error:#}"),
                    None,
                )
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

    pub(super) async fn run_script(&self, script: &Script, command: &str, stdin: Option<Vec<u8>>) {
        let long_running = script.when.is_none() && stdin.is_none();
        match self.run(script, command, stdin, long_running).await {
            Ok((status, _)) if status.success() => {
                if self.failing().remove(&script.name) {
                    self.report(&script.name, Level::Info, RUNS_AGAIN.into(), None)
                        .await;
                }
            }
            Ok((status, stderr)) => {
                let body = stderr_body(&stderr);
                self.fail(&script.name, stopped(status), body).await
            }
            Err(error) => {
                self.fail(
                    &script.name,
                    format!("Can't start the script: {error:#}"),
                    None,
                )
                .await
            }
        }
    }

    async fn run(
        &self,
        script: &Script,
        command: &str,
        stdin: Option<Vec<u8>>,
        long_running: bool,
    ) -> Result<(ExitStatus, Vec<u8>)> {
        let secret = random_token();
        let account = account(&script.user)?;
        let state = self.script_state(&script.name, &account)?;
        let mut process = as_user(&account, command)?;
        process
            .env(SECRET, &secret)
            .env(SOCKET, &self.socket)
            .env(STATE, &state)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        self.runs().insert(secret.clone(), script.name.clone());
        let ran = async {
            let mut child = process.spawn()?;
            let mut err = child.stderr.take().context("no stderr")?;
            let tail = tokio::spawn(async move {
                let mut ring = VecDeque::new();
                let mut chunk = [0u8; 4096];
                let mut out = tokio::io::stderr();
                loop {
                    let read = match err.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => read,
                    };
                    let _ = out.write_all(&chunk[..read]).await;
                    let slice = &chunk[..read];
                    if slice.len() >= MAX_STDERR {
                        ring.clear();
                        ring.extend(&slice[slice.len() - MAX_STDERR..]);
                    } else {
                        let extra = ring
                            .len()
                            .saturating_add(slice.len())
                            .saturating_sub(MAX_STDERR);
                        ring.drain(..extra);
                        ring.extend(slice);
                    }
                }
                Vec::from(ring)
            });
            if let Some(input) = stdin {
                let mut pipe = child.stdin.take().context("no stdin")?;
                pipe.write_all(&input).await?;
            }
            let status = if long_running && self.failing().contains(&script.name) {
                tokio::select! {
                    status = child.wait() => status?,
                    () = sleep(RECOVERY_DELAY) => {
                        if self.failing().remove(&script.name) {
                            self.report(
                                &script.name,
                                Level::Info,
                                RUNS_AGAIN.into(),
                                None,
                            )
                            .await;
                        }
                        child.wait().await?
                    }
                }
            } else {
                child.wait().await?
            };
            let stderr = tail.await.unwrap_or_default();
            Ok((status, stderr))
        }
        .await;
        self.runs().remove(&secret);
        ran
    }

    fn script_state(&self, name: &str, account: &User) -> Result<PathBuf> {
        let dir = self.script_states.join(name);
        DirBuilder::new()
            .recursive(true)
            .mode(0o711)
            .create(&self.script_states)
            .and_then(|()| DirBuilder::new().recursive(true).mode(0o700).create(&dir))
            .with_context(|| format!("creating {}", dir.display()))?;
        chown(&dir, Some(account.uid.as_raw()), Some(account.gid.as_raw()))
            .with_context(|| format!("giving {} to {}", dir.display(), account.name))?;
        Ok(dir)
    }

    async fn fail(&self, script: &str, summary: String, body: Option<Body>) {
        self.failing().insert(script.to_owned());
        self.report(script, Level::Warn, summary, body).await;
    }

    async fn report(&self, script: &str, level: Level, summary: String, body: Option<Body>) {
        if level != Level::Info {
            eprintln!("snitch: {summary}");
        }
        let mut message = Message::new(level, summary);
        message.key = Some(format!("snitch/{script}"));
        message.body = body;
        if let Err(error) = self.send(message).await {
            eprintln!("snitch: could not report it: {error:#}");
        }
    }

    pub(super) async fn send(&self, message: Message) -> Result<SourceDown> {
        let (reply, receive) = oneshot::channel();
        self.up.send(Up::Send(message, reply)).await?;
        receive.await?
    }
}

fn stopped(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("The script stopped with an error (exit {code})"),
        (None, Some(signal)) => format!("The script was killed by signal {signal}"),
        (None, None) => format!("The script stopped: {status}"),
    }
}

fn stderr_body(bytes: &[u8]) -> Option<Body> {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| Body {
        media_type: "text/plain".into(),
        data: trimmed.as_bytes().to_vec(),
    })
}

fn account(user: &str) -> Result<User> {
    User::from_name(user)?.with_context(|| format!("no user {user:?}"))
}

fn as_user(account: &User, command: &str) -> Result<Process> {
    if account.uid == nix::unistd::getuid() {
        let mut process = Process::new("sh");
        process.arg("-c").arg(command);
        return Ok(process);
    }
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
