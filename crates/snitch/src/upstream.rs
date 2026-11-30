use std::{convert::Infallible, time::Duration};

use anyhow::{Result, anyhow};
use psst_client::SourceClient;
use psst_protocol::{Message, Outcome, PrivateKey, PublicKey, SourceDown};
use tokio::{
    sync::{mpsc, oneshot},
    time::sleep,
};
use uuid::Uuid;

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(60);

pub enum Up {
    Send(Message, oneshot::Sender<Result<SourceDown>>),
    Confirm(Uuid, oneshot::Sender<Result<()>>),
}

pub struct Upstream {
    pub address: String,
    pub name: String,
    pub key: PrivateKey,
    pub server_key: PublicKey,
}

impl Upstream {
    pub async fn run(
        self,
        mut up: mpsc::Receiver<Up>,
        outcomes: mpsc::Sender<Outcome>,
    ) -> Infallible {
        let mut retry = FIRST_RETRY;
        loop {
            let connected = SourceClient::connect(
                &self.address,
                &self.name,
                self.key.clone(),
                self.server_key.clone(),
            )
            .await;
            match connected {
                Ok(client) => {
                    retry = FIRST_RETRY;
                    let Err(error) = session(client, &mut up, &outcomes).await;
                    eprintln!("snitch: lost {}: {error:#}", self.address);
                }
                Err(error) => eprintln!("snitch: can't reach {}: {error:#}", self.address),
            }
            sleep(retry).await;
            retry = (retry * 2).min(LAST_RETRY);
        }
    }
}

async fn session(
    mut client: SourceClient,
    up: &mut mpsc::Receiver<Up>,
    outcomes: &mpsc::Sender<Outcome>,
) -> Result<Infallible> {
    client.subscribe().await?;
    loop {
        tokio::select! {
            request = up.recv() => match request.ok_or_else(|| anyhow!("the snitch stopped"))? {
                Up::Send(message, reply) => {
                    let sent = client.send(&message).await;
                    pass_on(sent, reply)?;
                }
                Up::Confirm(question, reply) => {
                    let confirmed = client.confirm(question).await;
                    pass_on(confirmed, reply)?;
                }
            },
            outcome = client.next_outcome() => outcomes.send(outcome?).await?,
        }
    }
}

fn pass_on<T>(result: Result<T>, reply: oneshot::Sender<Result<T>>) -> Result<()> {
    let failure = result.as_ref().err().map(|error| anyhow!("{error:#}"));
    if reply.send(result).is_err() {
        eprintln!("snitch: a script left before its reply");
    }
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
