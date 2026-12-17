use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail, ensure};
use psst_protocol::{Message, Outcome, SourceDown};
use tokio::{io::BufReader, net::UnixStream, sync::oneshot};
use uuid::Uuid;

use super::Daemon;
use crate::command::{Command, Request, Response, read_line, write_line};

impl Daemon {
    pub(super) async fn answer_call(self: Arc<Self>, stream: UnixStream) -> Result<()> {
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
        let name = self
            .runs()
            .get(&request.secret)
            .cloned()
            .context("only the scripts the snitch starts can speak through it")?;
        let script = &self.scripts[&name];
        let owned = |key: &str| {
            ensure!(
                script.owns(key),
                "the script {name:?} can't write to {key:?}: its topics are {}",
                script.topics.join(", ")
            );
            Ok(())
        };
        match request.command {
            Command::Send { message } => {
                ensure!(message.form.is_none(), "a question goes through ask");
                if let Some(key) = &message.key {
                    owned(key)?;
                }
                self.sent(message).await.map(Call::Done)
            }
            Command::Ask { message, wait } => {
                ensure!(message.form.is_some(), "a question needs a form");
                owned(message.key.as_deref().context("a question needs a key")?)?;
                self.state().add_question(message.id, &name)?;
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
}

enum Call {
    Done(Response),
    Waiting(Uuid, oneshot::Receiver<Outcome>),
}
