use std::net::SocketAddr;

use futures_util::{SinkExt, StreamExt};
use psst_protocol::{Level, Message, PrivateKey, ServerFrame, Signed, SourceFrame, generate_key};
use psst_server::Settings;
use tokio::net::TcpListener;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Message as Frame, protocol::frame::coding::CloseCode},
};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

struct Server {
    address: SocketAddr,
    laptop: PrivateKey,
    stranger: PrivateKey,
    _dir: tempfile::TempDir,
}

async fn start() -> Server {
    let dir = tempfile::tempdir().unwrap();
    let laptop = generate_key(&dir.path().join("laptop")).unwrap();
    let stranger = generate_key(&dir.path().join("stranger")).unwrap();
    let settings = dir.path().join("server.toml");
    std::fs::write(
        &settings,
        format!(
            "listen = \"127.0.0.1:0\"\ndata = {:?}\n[sources]\nlaptop = {:?}\n",
            dir.path().join("data"),
            laptop.public_key().to_openssh().unwrap(),
        ),
    )
    .unwrap();
    let settings = Settings::read(&settings).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { psst_server::serve(settings, listener).await.unwrap() });
    Server {
        address,
        laptop,
        stranger,
        _dir: dir,
    }
}

async fn connect(server: &Server) -> Socket {
    connect_async(format!("ws://{}/sources", server.address))
        .await
        .unwrap()
        .0
}

async fn send(
    socket: &mut Socket,
    signer: &str,
    key: &PrivateKey,
    message: &Message,
) -> ServerFrame {
    let frame = SourceFrame::Message(Signed::sign(signer, key, message).unwrap());
    socket
        .send(Frame::text(serde_json::to_string(&frame).unwrap()))
        .await
        .unwrap();
    let Some(Ok(Frame::Text(reply))) = socket.next().await else {
        panic!("no reply")
    };
    serde_json::from_str(&reply).unwrap()
}

#[tokio::test]
async fn takes_signed_messages_once() {
    let server = start().await;
    let mut socket = connect(&server).await;
    let message = Message::new(Level::Info, "backup done");
    let received = ServerFrame::Received {
        signer: "laptop".into(),
        id: message.id,
    };
    assert_eq!(
        send(&mut socket, "laptop", &server.laptop, &message).await,
        received
    );
    assert_eq!(
        send(&mut socket, "laptop", &server.laptop, &message).await,
        received
    );
}

#[tokio::test]
async fn refuses_forged_and_unknown_sources() {
    let server = start().await;
    let mut socket = connect(&server).await;
    let message = Message::new(Level::Info, "backup done");
    let refused = |signer: &str, reason: &str| ServerFrame::Refused {
        signer: signer.into(),
        id: message.id,
        reason: reason.into(),
    };
    assert_eq!(
        send(&mut socket, "laptop", &server.stranger, &message).await,
        refused("laptop", "bad signature: public key is incorrect")
    );
    assert_eq!(
        send(&mut socket, "stranger", &server.stranger, &message).await,
        refused("stranger", "unknown source")
    );
}

#[tokio::test]
async fn closes_on_a_frame_that_isnt_psst() {
    let server = start().await;
    let mut socket = connect(&server).await;
    socket.send(Frame::text("hello")).await.unwrap();
    let Some(Ok(Frame::Close(Some(close)))) = socket.next().await else {
        panic!("not closed")
    };
    assert_eq!(close.code, CloseCode::Policy);
}
