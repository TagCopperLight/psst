use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{Router, body::Bytes, extract::State, routing::post};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use psst_e2e::{on_key, question_on};
use psst_protocol::{Level, Message, Reply, Request};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use web_push_native::{Auth, decrypt, p256::SecretKey};

use crate::{
    notify::Notifier,
    push::Pusher,
    store::Store,
    upstream::{Server, Upstream},
};

struct Phone {
    secret: SecretKey,
    auth: Auth,
    pushes: mpsc::UnboundedReceiver<Bytes>,
    subscription: String,
}

async fn phone() -> Phone {
    let (sender, pushes) = mpsc::unbounded_channel();
    let router = Router::new()
        .route(
            "/push",
            post(
                |State(sender): State<mpsc::UnboundedSender<Bytes>>, body: Bytes| async move {
                    sender.send(body).unwrap();
                },
            ),
        )
        .with_state(sender);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).unwrap();
    let secret = SecretKey::from_slice(&bytes).unwrap();
    let mut auth = [0; 16];
    getrandom::fill(&mut auth).unwrap();
    let public = secret.public_key().to_sec1_bytes();
    let subscription = json!({
        "endpoint": format!("http://{address}/push"),
        "keys": { "p256dh": URL_SAFE_NO_PAD.encode(public), "auth": URL_SAFE_NO_PAD.encode(auth) },
    });
    Phone {
        secret,
        auth: Auth::clone_from_slice(&auth),
        pushes,
        subscription: subscription.to_string(),
    }
}

impl Phone {
    async fn next(&mut self) -> Value {
        let body = tokio::time::timeout(Duration::from_secs(10), self.pushes.recv())
            .await
            .expect("no push came")
            .unwrap();
        let clear = decrypt(body.to_vec(), &self.secret, &self.auth).unwrap();
        serde_json::from_slice(&clear).unwrap()
    }
}

#[tokio::test]
async fn notifies_what_arrived_after_the_last_handled_message() {
    drop(rustls::crypto::ring::default_provider().install_default());
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    source
        .send(&Message::new(Level::Error, "handled before"))
        .await
        .unwrap();
    let mut view = server.view().await;
    let Reply::Messages { messages } = view
        .request(Request::Received {
            after: 0,
            limit: 10,
        })
        .await
        .unwrap()
    else {
        panic!("no messages")
    };
    source
        .send(&Message::new(Level::Warn, "missed while away"))
        .await
        .unwrap();
    source.send(&on_key(Level::Error, "backup")).await.unwrap();

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("web.db")).unwrap();
    store.set_cursor(messages[0].seq).unwrap();
    let mut phone = phone().await;
    store.subscribed_device(&phone.subscription).unwrap();
    let store = Arc::new(Mutex::new(store));
    let pusher = Arc::new(Pusher::open(dir.path(), "https://psst.test/").unwrap());
    let link = Arc::new(Server {
        address: server.url.clone(),
        name: "cli".into(),
        key: server.cli.clone(),
    });
    let _upstream = Upstream::start(link, Notifier::new(store, pusher));

    let mut got = [phone.next().await, phone.next().await];
    got.sort_by_key(|item| item["body"].to_string());
    assert_eq!(got[0]["title"], "Warn · laptop");
    assert_eq!(got[0]["body"], "missed while away");
    assert_eq!(got[1]["title"], "Error · laptop · backup");
    assert_eq!(got[1]["body"], "news on backup");

    source.send(&question_on("drift")).await.unwrap();
    let asked = phone.next().await;
    assert_eq!(asked["tag"], "topic:laptop/drift");
    assert_eq!(asked["url"], "/topic/laptop/drift");
}
