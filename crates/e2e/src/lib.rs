use std::{
    net::{SocketAddr, TcpListener as StdListener},
    path::PathBuf,
};

use psst_client::{SourceClient, ViewClient};
use psst_protocol::{PrivateKey, PublicKey, generate_key};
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
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let server_key = key("data/server.key").public_key().clone();
    let public = |key: &PrivateKey| key.public_key().to_openssh().unwrap();
    let path = dir.path().join("server.toml");
    let text = format!(
        "listen = \"127.0.0.1:0\"\ndata = {data:?}\n{settings}\n[sources]\nlaptop = {:?}\n[views]\ncli = {:?}\n",
        public(&laptop),
        public(&cli),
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
