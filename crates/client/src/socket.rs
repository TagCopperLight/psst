use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use serde::{Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpStream, UnixStream},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, accept_async, client_async_tls,
    tungstenite::{
        Message as Frame, client::IntoClientRequest, protocol::frame::coding::CloseCode,
    },
};

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

pub type ClientSocket = Socket<MaybeTlsStream<Box<dyn Stream>>>;

pub struct Socket<S>(WebSocketStream<S>);

impl ClientSocket {
    pub async fn connect(address: &str, path: &str) -> Result<Self> {
        if let Some(local) = address.strip_prefix("unix:") {
            let stream = UnixStream::connect(local)
                .await
                .with_context(|| format!("connecting to {local}"))?;
            return handshake(format!("ws://localhost/{path}"), Box::new(stream)).await;
        }
        let url = format!("{}/{path}", address.trim_end_matches('/'));
        let request = url.as_str().into_client_request()?;
        let uri = request.uri();
        let host = uri.host().with_context(|| format!("{url} has no host"))?;
        let port = match (uri.port_u16(), uri.scheme_str()) {
            (Some(port), _) => port,
            (None, Some("wss")) => 443,
            (None, Some("ws")) => 80,
            _ => bail!("{url} isn't a ws:// or wss:// address"),
        };
        let stream = TcpStream::connect((host.trim_matches(['[', ']']), port))
            .await
            .with_context(|| format!("connecting to {url}"))?;
        handshake(request, Box::new(stream)).await
    }
}

async fn handshake(
    request: impl IntoClientRequest + Unpin,
    stream: Box<dyn Stream>,
) -> Result<ClientSocket> {
    let (socket, _) = client_async_tls(request, stream).await?;
    Ok(Socket(socket))
}

impl Socket<UnixStream> {
    pub async fn accept(stream: UnixStream) -> Result<Self> {
        Ok(Socket(accept_async(stream).await?))
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Socket<S> {
    pub async fn send(&mut self, frame: &impl Serialize) -> Result<()> {
        self.0
            .send(Frame::text(serde_json::to_string(frame)?))
            .await?;
        Ok(())
    }

    pub async fn receive<T: DeserializeOwned>(&mut self) -> Result<T> {
        self.next().await?.context("the connection closed")
    }

    pub async fn next<T: DeserializeOwned>(&mut self) -> Result<Option<T>> {
        while let Some(frame) = self.0.next().await {
            match frame? {
                Frame::Text(text) => return Ok(Some(serde_json::from_str(&text)?)),
                Frame::Close(Some(close)) if close.code != CloseCode::Normal => {
                    bail!("the connection closed: {}", close.reason)
                }
                Frame::Close(_) => return Ok(None),
                Frame::Binary(_) => bail!("psst frames are text"),
                Frame::Ping(_) | Frame::Pong(_) | Frame::Frame(_) => {}
            }
        }
        Ok(None)
    }

    pub async fn close(&mut self, reason: &str) -> Result<()> {
        let close = tokio_tungstenite::tungstenite::protocol::CloseFrame {
            code: CloseCode::Policy,
            reason: reason.to_string().into(),
        };
        self.0.close(Some(close)).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_wss_address_reaches_the_tls_handshake() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("wss://127.0.0.1:{}", listener.local_addr().unwrap().port());
        tokio::spawn(async move { drop(listener.accept().await) });
        assert!(ClientSocket::connect(&address, "sources").await.is_err());
    }
}
