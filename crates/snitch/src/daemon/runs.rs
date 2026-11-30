use std::{
    convert::Infallible,
    process::{ExitStatus, Stdio},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use jiff::Timestamp;
use psst_protocol::{Level, Message, SourceDown, random_token};
use tokio::{io::AsyncWriteExt, process::Command as Process, sync::oneshot, time::sleep};

use super::Daemon;
use crate::{
    command::{SECRET, SOCKET},
    schedule::next_run,
    settings::Script,
    upstream::Up,
};

const RESTART_DELAY: Duration = Duration::from_secs(5);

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

    pub(super) async fn run_script(&self, script: &Script, command: &str, stdin: Option<Vec<u8>>) {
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

    pub(super) async fn report(&self, summary: String) {
        eprintln!("snitch: {summary}");
        if let Err(error) = self.send(Message::new(Level::Warn, summary)).await {
            eprintln!("snitch: could not report it: {error:#}");
        }
    }

    pub(super) async fn send(&self, message: Message) -> Result<SourceDown> {
        let (reply, receive) = oneshot::channel();
        self.up.send(Up::Send(message, reply)).await?;
        receive.await?
    }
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
