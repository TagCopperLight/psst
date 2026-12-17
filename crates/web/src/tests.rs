use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{Router, body::Bytes, extract::State, routing::post};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jiff::SignedDuration;
use psst_e2e::{on_key, question_on};
use psst_protocol::{Level, Message, Reply, Request};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;
use web_push_native::{Auth, decrypt, p256::SecretKey};
use webauthn_rs::prelude::Url;

use crate::{
    api,
    app::App,
    notify::Notifier,
    push::Pusher,
    settings::Settings,
    store::{Approval, Store},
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
    assert_eq!(asked["category"], "question");
    assert_eq!(asked["source"], "laptop");
    assert_eq!(asked["key"], "drift");
}

#[tokio::test]
async fn native_pairing_bearer_auth_and_sliding_cookie() {
    drop(rustls::crypto::ring::default_provider().install_default());
    let server = psst_e2e::start().await;
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        name: "web".into(),
        server: server.url.clone(),
        listen: "127.0.0.1:0".parse().unwrap(),
        origin: Url::parse("https://psst.test/").unwrap(),
        data: dir.path().to_path_buf(),
        session: SignedDuration::from_hours(24 * 30),
    };
    let app = App::start(settings).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = api::router(app.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let base = format!("http://{addr}");
    let http = reqwest::Client::new();

    let started = http
        .post(format!("{base}/api/pair"))
        .header("content-type", "application/json")
        .body(json!({ "hint": "Android (Pixel)" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(started.status(), 200);
    let pairing_cookie = started
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap().to_string())
        .find(|s| s.starts_with("psst_pairing="))
        .unwrap();
    let start_body: Value = serde_json::from_str(&started.text().await.unwrap()).unwrap();
    let code = start_body["code"].as_str().unwrap().to_string();

    let unapproved = http
        .post(format!("{base}/api/pair/complete"))
        .header("cookie", &pairing_cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(unapproved.status(), 403);

    app.store()
        .approve(
            &code,
            &Approval {
                name: "Phone".into(),
                acts: false,
                approver: "cli".into(),
            },
        )
        .unwrap();

    let completed = http
        .post(format!("{base}/api/pair/complete"))
        .header("cookie", &pairing_cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(completed.status(), 200);
    let body: Value = serde_json::from_str(&completed.text().await.unwrap()).unwrap();
    assert_eq!(body["device"]["name"], "Phone");
    assert_eq!(body["device"]["acts"], false);
    assert!(!body["vapid"].as_str().unwrap().is_empty());
    let device_id: Uuid = body["device_id"].as_str().unwrap().parse().unwrap();
    let token = body["session_token"].as_str().unwrap().to_string();

    let replay = http
        .post(format!("{base}/api/pair/complete"))
        .header("cookie", &pairing_cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), 404);

    let me_bearer = http
        .get(format!("{base}/api/me"))
        .header("authorization", format!("Bearer {token}"))
        .send()
        .await
        .unwrap();
    assert_eq!(me_bearer.status(), 200);
    let me_json: Value = serde_json::from_str(&me_bearer.text().await.unwrap()).unwrap();
    assert_eq!(me_json["device"]["name"], "Phone");
    assert_eq!(me_json["device"]["acts"], false);

    let me_cookie = http
        .get(format!("{base}/api/me"))
        .header("cookie", format!("psst_session={token}"))
        .send()
        .await
        .unwrap();
    assert_eq!(me_cookie.status(), 200);
    let refreshed = me_cookie
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|s| s.starts_with(&format!("psst_session={token};")));
    assert!(refreshed);

    let sub = http
        .put(format!("{base}/api/push"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            json!({
                "subscription": {
                    "endpoint": "https://push.example/up/abc",
                    "keys": { "p256dh": "k", "auth": "a" }
                }
            })
            .to_string(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(sub.status(), 200);
    assert_eq!(app.store().subscriptions().unwrap().len(), 1);

    let ack_readonly = http
        .post(format!("{base}/api/acknowledge"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(json!({ "source": "laptop", "key": "disk" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(ack_readonly.status(), 403);

    app.store().remove_device(device_id).unwrap();
    let revoked = http
        .get(format!("{base}/api/me"))
        .header("authorization", format!("Bearer {token}"))
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), 401);
}
