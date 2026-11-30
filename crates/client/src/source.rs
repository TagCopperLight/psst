use std::collections::VecDeque;

use anyhow::{Result, bail, ensure};
use psst_protocol::{
    Confirmation, Message, Outcome, PrivateKey, PublicKey, Signed, SourceDown, SourceUp,
};
use uuid::Uuid;

use crate::socket::ClientSocket;

pub struct SourceClient {
    socket: ClientSocket,
    name: String,
    key: PrivateKey,
    server_key: PublicKey,
    outcomes: VecDeque<Outcome>,
}

impl SourceClient {
    pub async fn connect(
        server: &str,
        name: &str,
        key: PrivateKey,
        server_key: PublicKey,
    ) -> Result<Self> {
        let socket = ClientSocket::connect(server, "sources").await?;
        Ok(Self {
            socket,
            name: name.into(),
            key,
            server_key,
            outcomes: VecDeque::new(),
        })
    }

    pub async fn send(&mut self, message: &Message) -> Result<SourceDown> {
        let signed = Signed::sign(&self.name, &self.key, message)?;
        self.socket.send(&SourceUp::Message(signed)).await?;
        self.reply().await
    }

    pub async fn subscribe(&mut self) -> Result<()> {
        self.socket
            .send(&SourceUp::Subscribe {
                sources: vec![self.name.clone()],
            })
            .await
    }

    pub async fn next_outcome(&mut self) -> Result<Outcome> {
        if let Some(outcome) = self.outcomes.pop_front() {
            return Ok(outcome);
        }
        match self.socket.receive().await? {
            SourceDown::Outcome(signed) => self.open(&signed),
            other => bail!("unexpected frame while waiting for an outcome: {other:?}"),
        }
    }

    pub async fn confirm(&mut self, question: Uuid) -> Result<()> {
        let signed = Signed::sign(&self.name, &self.key, &Confirmation { question })?;
        self.socket.send(&SourceUp::Confirm(signed)).await?;
        match self.reply().await? {
            SourceDown::Confirmed {
                question: confirmed,
                ..
            }
            | SourceDown::Queued { id: confirmed, .. }
                if confirmed == question =>
            {
                Ok(())
            }
            other => bail!("the server didn't confirm {question}: {other:?}"),
        }
    }

    async fn reply(&mut self) -> Result<SourceDown> {
        loop {
            match self.socket.receive().await? {
                SourceDown::Outcome(signed) => {
                    let outcome = self.open(&signed)?;
                    self.outcomes.push_back(outcome);
                }
                reply => return Ok(reply),
            }
        }
    }

    fn open(&self, signed: &Signed<Outcome>) -> Result<Outcome> {
        let outcome = signed.open(&self.server_key)?;
        ensure!(
            outcome.source == self.name,
            "an outcome for {:?}",
            outcome.source
        );
        Ok(outcome)
    }
}
