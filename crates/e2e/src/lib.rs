use std::{
    net::{SocketAddr, TcpListener as StdListener},
    path::PathBuf,
};

use psst_client::{SourceClient, ViewClient};
use psst_protocol::{
    Event, Form, Item, Level, Message, Outcome, PrivateKey, PublicKey, Reply, Request, Topic,
    generate_key,
};
use psst_relay::Relay;
use psst_server::Settings;
use tempfile::TempDir;
use tokio::{net::TcpListener, task::JoinHandle};

pub struct TestServer {
    pub url: String,
    pub dir: TempDir,
    pub laptop: PrivateKey,
    pub stranger: PrivateKey,
    pub cli: PrivateKey,
    pub reader: PrivateKey,
    pub cli_key: PathBuf,
    pub server_key: PublicKey,
    address: SocketAddr,
    settings: PathBuf,
}

pub struct TestRelay {
    pub address: String,
    task: JoinHandle<()>,
}

pub async fn start() -> TestServer {
    start_with("").await
}

pub async fn start_with(settings: &str) -> TestServer {
    let server = offline(settings);
    server.go_online().await;
    server
}

pub fn offline(settings: &str) -> TestServer {
    let dir = tempfile::tempdir().unwrap();
    let key = |name: &str| generate_key(&dir.path().join(name)).unwrap();
    let (laptop, stranger, cli) = (key("laptop.key"), key("stranger.key"), key("cli.key"));
    let reader = key("reader.key");
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let server_key = key("data/server.key").public_key().clone();
    let public = |key: &PrivateKey| key.public_key().to_openssh().unwrap();
    let path = dir.path().join("server.toml");
    let text = format!(
        "listen = \"127.0.0.1:0\"\ndata = {data:?}\n{settings}\n[sources]\nlaptop = {:?}\n[views]\ncli = {{ key = {:?}, acts = true }}\nreader = {{ key = {:?} }}\n",
        public(&laptop),
        public(&cli),
        public(&reader),
    );
    std::fs::write(&path, text).unwrap();
    let address = StdListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    TestServer {
        url: format!("ws://{address}"),
        cli_key: dir.path().join("cli.key"),
        dir,
        laptop,
        stranger,
        cli,
        reader,
        server_key,
        address,
        settings: path,
    }
}

impl TestServer {
    pub async fn go_online(&self) {
        let settings = Settings::read(&self.settings).unwrap();
        let listener = TcpListener::bind(self.address).await.unwrap();
        tokio::spawn(async move { psst_server::serve(settings, listener).await.unwrap() });
    }

    pub async fn source(&self) -> SourceClient {
        self.source_as("laptop", &self.laptop).await
    }

    pub async fn source_as(&self, name: &str, key: &PrivateKey) -> SourceClient {
        self.source_at(&self.url, name, key).await
    }

    pub async fn source_at(&self, address: &str, name: &str, key: &PrivateKey) -> SourceClient {
        SourceClient::connect(address, name, key.clone(), self.server_key.clone())
            .await
            .unwrap()
    }

    pub async fn view(&self) -> ViewClient {
        ViewClient::connect(&self.url, "cli", &self.cli)
            .await
            .unwrap()
    }

    pub fn relay(&self) -> TestRelay {
        let socket = self.dir.path().join("relay.sock");
        let settings = psst_relay::Settings {
            server: self.url.clone(),
            socket: socket.clone(),
            state: self.dir.path().join("relay"),
        };
        let relay = Relay::bind(settings).unwrap();
        let task = tokio::spawn(async move { relay.run().await.unwrap() });
        TestRelay {
            address: format!("unix:{}", socket.display()),
            task,
        }
    }
}

impl TestRelay {
    pub fn stop(self) {
        self.task.abort();
    }
}

pub fn on_key(level: Level, key: &str) -> Message {
    let mut message = Message::new(level, format!("news on {key}"));
    message.key = Some(key.into());
    message
}

pub fn question_on(key: &str) -> Message {
    let mut message = on_key(Level::Warn, key);
    let choices = vec!["apply".into(), "revert".into()];
    let items = vec![Item {
        label: "/etc/hosts".into(),
        choices,
    }];
    message.form = Some(Form {
        items,
        expires: None,
    });
    message
}

pub async fn next_topic(view: &mut ViewClient) -> Topic {
    loop {
        if let Event::Topic(topic) = view.next_event().await.unwrap() {
            return topic;
        }
    }
}

pub async fn next_outcome(view: &mut ViewClient) -> Outcome {
    loop {
        if let Event::Outcome(outcome) = view.next_event().await.unwrap() {
            return outcome;
        }
    }
}

pub async fn topics(view: &mut ViewClient) -> Vec<Topic> {
    let Reply::Topics { topics } = view.request(Request::Topics).await.unwrap() else {
        panic!("no topics")
    };
    topics
}

pub async fn messages(view: &mut ViewClient, request: Request) -> Vec<Message> {
    let Reply::Messages { messages } = view.request(request).await.unwrap() else {
        panic!("no messages")
    };
    messages
        .iter()
        .map(|record| record.message().unwrap())
        .collect()
}
