use futures_util::{SinkExt, StreamExt};
use psst_client::SourceClient;
use psst_protocol::{Level, Message, SourceDown};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Message as Frame, protocol::frame::coding::CloseCode},
};

#[tokio::test]
async fn takes_signed_messages_once() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    let message = Message::new(Level::Info, "backup done");
    let received = SourceDown::Received {
        signer: "laptop".into(),
        id: message.id,
    };
    assert_eq!(source.send(&message).await.unwrap(), received);
    assert_eq!(source.send(&message).await.unwrap(), received);
}

#[tokio::test]
async fn refuses_forged_and_unknown_sources() {
    let server = psst_e2e::start().await;
    let message = Message::new(Level::Info, "backup done");
    let refused = |signer: &str, reason: &str| SourceDown::Refused {
        signer: signer.into(),
        id: message.id,
        reason: reason.into(),
    };
    let mut forger = SourceClient::connect(&server.url, "laptop", server.stranger.clone())
        .await
        .unwrap();
    assert_eq!(
        forger.send(&message).await.unwrap(),
        refused("laptop", "bad signature: public key is incorrect")
    );
    let mut stranger = SourceClient::connect(&server.url, "stranger", server.stranger.clone())
        .await
        .unwrap();
    assert_eq!(
        stranger.send(&message).await.unwrap(),
        refused("stranger", "unknown source")
    );
}

#[tokio::test]
async fn closes_on_a_frame_that_isnt_psst() {
    let server = psst_e2e::start().await;
    let (mut socket, _) = connect_async(format!("{}/sources", server.url))
        .await
        .unwrap();
    socket.send(Frame::text("hello")).await.unwrap();
    let Some(Ok(Frame::Close(Some(close)))) = socket.next().await else {
        panic!("not closed")
    };
    assert_eq!(close.code, CloseCode::Policy);
}
