use anyhow::Result;
use psst_protocol::{Message, PrivateKey, Signed, SourceDown, SourceUp};

use crate::socket::Socket;

pub struct SourceClient {
    socket: Socket,
    name: String,
    key: PrivateKey,
}

impl SourceClient {
    pub async fn connect(server: &str, name: &str, key: PrivateKey) -> Result<Self> {
        let socket = Socket::connect(server, "sources").await?;
        Ok(Self {
            socket,
            name: name.into(),
            key,
        })
    }

    pub async fn send(&mut self, message: &Message) -> Result<SourceDown> {
        let signed = Signed::sign(&self.name, &self.key, message)?;
        self.socket.send(&SourceUp::Message(signed)).await?;
        self.socket.receive().await
    }
}
