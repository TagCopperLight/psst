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
                let key = message.key.context("a question needs a key")?;
                message.key = Some(format!("{script}/{key}"));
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
}

enum Call {
    Done(Response),
    Waiting(Uuid, oneshot::Receiver<Outcome>),
}
