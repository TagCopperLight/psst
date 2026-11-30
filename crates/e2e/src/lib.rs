use std::path::PathBuf;

use psst_client::{SourceClient, ViewClient};
use psst_protocol::{PrivateKey, PublicKey, generate_key};
use psst_server::Settings;
use tempfile::TempDir;
use tokio::net::TcpListener;

pub struct TestServer {
    pub url: String,
    pub dir: TempDir,
    pub laptop: PrivateKey,
    pub stranger: PrivateKey,
    pub cli: PrivateKey,
    pub cli_key: PathBuf,
    pub server_key: PublicKey,
}

pub async fn start() -> TestServer {
    start_with("").await
}

pub async fn start_with(settings: &str) -> TestServer {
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
    let settings = Settings::read(&path).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { psst_server::serve(settings, listener).await.unwrap() });
    let cli_key = dir.path().join("cli.key");
    TestServer {
        url,
        dir,
        laptop,
        stranger,
        cli,
        cli_key,
        server_key,
    }
}

impl TestServer {
    pub async fn source(&self) -> SourceClient {
        self.source_as("laptop", &self.laptop).await
    }

    pub async fn source_as(&self, name: &str, key: &PrivateKey) -> SourceClient {
        SourceClient::connect(&self.url, name, key.clone(), self.server_key.clone())
            .await
            .unwrap()
    }

    pub async fn view(&self) -> ViewClient {
        ViewClient::connect(&self.url, "cli", &self.cli)
            .await
            .unwrap()
    }
}
