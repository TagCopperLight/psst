use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use serde::{Serialize, de::DeserializeOwned};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message as Frame,
};

pub struct Socket(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Socket {
    pub async fn connect(server: &str, path: &str) -> Result<Self> {
        let url = format!("{}/{path}", server.trim_end_matches('/'));
        let (socket, _) = connect_async(&url)
            .await
            .with_context(|| format!("connecting to {url}"))?;
        Ok(Self(socket))
    }

    pub async fn send(&mut self, frame: &impl Serialize) -> Result<()> {
        self.0
            .send(Frame::text(serde_json::to_string(frame)?))
            .await?;
        Ok(())
    }

    pub async fn receive<T: DeserializeOwned>(&mut self) -> Result<T> {
        loop {
            match self
                .0
                .next()
                .await
                .context("the server closed the connection")??
            {
                Frame::Text(text) => return Ok(serde_json::from_str(&text)?),
                Frame::Close(Some(close)) => {
                    bail!("the server closed the connection: {}", close.reason)
                }
                Frame::Close(None) => bail!("the server closed the connection"),
                Frame::Binary(_) => bail!("the server sent a binary frame"),
                Frame::Ping(_) | Frame::Pong(_) | Frame::Frame(_) => {}
            }
        }
    }
}
