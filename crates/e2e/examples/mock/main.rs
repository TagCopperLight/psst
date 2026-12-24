mod data;

use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use axum::{
    Router,
    extract::{self, Query, State},
    http::{StatusCode, header},
    response::{AppendHeaders, Html, IntoResponse, Redirect, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use clap::Parser;
use psst_client::{SourceClient, ViewClient};
use psst_protocol::{PrivateKey, PublicKey, Request, SourceDown, check_health, generate_key};
use rusqlite::{Connection, params};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::{
    net::TcpListener,
    process::{Child, Command},
    runtime::Runtime,
    signal::unix::{SignalKind, signal},
    sync::Mutex,
};
use uuid::Uuid;

use data::{SOURCES, Sent};

const PHOTO: &[u8] = include_bytes!("../../../../assets/home.png");
const PICTURE: &[u8] = include_bytes!("../../../web/ui/public/icon-512.png");
const VIEW: &str = "mock";
const ACTS: &str = "mock-acts";
const READS: &str = "mock-reads";

#[derive(Parser)]
#[command(about = "Serve the web app over made-up data that covers every state it can show")]
struct Cli {
    #[arg(long, default_value_t = 7790, help = "The page listing the states")]
    port: u16,
    #[arg(long, default_value_t = 7781, help = "The web app full of news")]
    full: u16,
    #[arg(long, default_value_t = 7782, help = "The web app with nothing to say")]
    quiet: u16,
    #[arg(
        long,
        help = "The psst-web binary [default: the one built next to this]"
    )]
    web: Option<PathBuf>,
}

struct World {
    dir: PathBuf,
    web: PathBuf,
    port: u16,
    server_port: u16,
    keys: HashMap<&'static str, PrivateKey>,
    view: PrivateKey,
    server_key: PublicKey,
    server: Mutex<Option<Server>>,
    _serving: Child,
}

struct Mock {
    port: u16,
    full: World,
    quiet: World,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let web = match cli.web {
        Some(web) => web,
        None => std::env::current_exe()?
            .parent()
            .and_then(Path::parent)
            .context("the mock runs from cargo's target directory")?
            .join("psst-web"),
    };
    ensure!(
        web.exists(),
        "{} is missing: run cargo build -p psst-web",
        web.display()
    );
    let dir = tempfile::tempdir()?;
    let (full, quiet) = tokio::try_join!(
        async {
            let world = World::start(dir.path().join("full"), &web, cli.full).await?;
            world.send(data::full(PHOTO, PICTURE)).await?;
            world.settle().await?;
            anyhow::Ok(world)
        },
        async {
            let world = World::start(dir.path().join("quiet"), &web, cli.quiet).await?;
            world.send(data::quiet()).await?;
            anyhow::Ok(world)
        }
    )?;
    let mock = Arc::new(Mock {
        port: cli.port,
        full,
        quiet,
    });
    let mut terminated = signal(SignalKind::terminate())?;
    let router = Router::new()
        .route("/", get(index))
        .route("/as/{who}", get(become_device))
        .route("/server/{state}", get(switch))
        .route("/send/{kind}", get(send))
        .route("/approve/{code}", get(approve))
        .with_state(mock);
    let listener = TcpListener::bind(("127.0.0.1", cli.port)).await?;
    println!("Every state is listed at http://localhost:{}", cli.port);
    tokio::select! {
        served = axum::serve(listener, router) => served?,
        stopped = tokio::signal::ctrl_c() => stopped?,
        _ = terminated.recv() => {}
    }
    Ok(())
}

impl World {
    async fn start(dir: PathBuf, web: &Path, port: u16) -> Result<Self> {
        TcpListener::bind(("127.0.0.1", port))
            .await
            .with_context(|| format!("port {port} is taken"))?;
        let web_data = dir.join("web");
        std::fs::create_dir_all(dir.join("server"))?;
        std::fs::create_dir_all(&web_data)?;
        let keys: HashMap<_, _> = SOURCES
            .into_iter()
            .enumerate()
            .map(|(index, name)| Ok((name, generate_key(&dir.join(format!("{index}.key")))?)))
            .collect::<Result<_>>()?;
        let view = generate_key(&dir.join("view.key"))?;
        let web_key = generate_key(&web_data.join("web.key"))?;
        let server_key = generate_key(&dir.join("server/server.key"))?
            .public_key()
            .clone();
        let server_port = free_port().await?;
        let mut settings = format!(
            "listen = \"127.0.0.1:{server_port}\"\ndata = {:?}\n[views]\n",
            dir.join("server")
        );
        for (name, key) in [("web", &web_key), (VIEW, &view)] {
            let public = key.public_key().to_openssh()?;
            settings += &format!("{name} = {{ key = {public:?}, acts = true }}\n");
        }
        settings += "[sources]\n";
        settings += &format!("web = {:?}\n", web_key.public_key().to_openssh()?);
        for (name, key) in &keys {
            settings += &format!("{name:?} = {:?}\n", key.public_key().to_openssh()?);
        }
        std::fs::write(dir.join("server.toml"), settings)?;
        std::fs::write(
            dir.join("web.toml"),
            format!(
                "name = \"web\"\nserver = \"ws://127.0.0.1:{server_port}\"\nlisten = \"127.0.0.1:{port}\"\norigin = \"http://localhost:{port}\"\ndata = {web_data:?}\n"
            ),
        )?;
        let server = Server::start(&dir, server_port).await?;
        let serving = Command::new(web)
            .arg("--settings")
            .arg(dir.join("web.toml"))
            .arg("serve")
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let world = Self {
            dir,
            web: web.into(),
            port,
            server_port,
            keys,
            view,
            server_key,
            server: Mutex::new(Some(server)),
            _serving: serving,
        };
        world.wait().await?;
        world.add_devices()?;
        Ok(world)
    }

    async fn wait(&self) -> Result<()> {
        let address = SocketAddr::from(([127, 0, 0, 1], self.port));
        for _ in 0..100 {
            if tokio::task::spawn_blocking(move || check_health(address))
                .await?
                .is_ok()
            {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        bail!("psst-web didn't start on port {}", self.port)
    }

    fn address(&self) -> String {
        format!("ws://127.0.0.1:{}", self.server_port)
    }

    async fn send(&self, sent: Vec<Sent>) -> Result<()> {
        let address = self.address();
        let mut sources = HashMap::new();
        for Sent { source, message } in sent {
            if !sources.contains_key(source) {
                let key = self.keys[source].clone();
                let client = SourceClient::connect(&address, source, key, self.server_key.clone());
                sources.insert(source, client.await?);
            }
            let client = sources.get_mut(source).context("just connected")?;
            if let SourceDown::Refused { reason, .. } = client.send(&message).await? {
                bail!("the server refused {:?}: {reason}", message.summary);
            }
        }
        Ok(())
    }

    async fn settle(&self) -> Result<()> {
        let mut view = ViewClient::connect(&self.address(), VIEW, &self.view).await?;
        for topic in data::ACKNOWLEDGED {
            let (source, key) = (topic.source.into(), topic.key.into());
            view.request(Request::Acknowledge { source, key }).await?;
        }
        let (source, key) = (data::FORGOTTEN.source.into(), data::FORGOTTEN.key.into());
        view.request(Request::Forget { source, key }).await?;
        let rules = json!({
            "lowest": "warn",
            "sources": { "router": "error", "ci": "mute" },
            "topics": {
                "nas": { "disk/root": "info", "smart/sdb": "mute" },
                "a-source-with-a-rather-long-name": {
                    "a/key/with/many/segments/and-a-last-segment-that-goes-on-and-on": "error",
                },
            },
        });
        self.store()?.execute(
            "INSERT INTO rules (id, rules) VALUES (0, ?1)",
            [rules.to_string()],
        )?;
        Ok(())
    }

    fn store(&self) -> Result<Connection> {
        Ok(Connection::open(self.dir.join("web/web.db"))?)
    }

    fn add_devices(&self) -> Result<()> {
        let store = self.store()?;
        let devices = [
            ("Android (acts)", true, 0, false, Some(ACTS)),
            ("Android (only reads)", false, 120, false, Some(READS)),
            ("Laptop", true, 40, true, None),
            (
                "Tablet in the living room with a long name",
                false,
                86_400 * 12,
                true,
                None,
            ),
        ];
        let now = data::ago(0).as_second();
        for (name, acts, idle, notifies, token) in devices {
            let id = Uuid::now_v7();
            let subscription = notifies.then_some("{}");
            store.execute(
                "INSERT INTO devices (id, name, acts, added, used, subscription) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, name, acts, now - 86_400 * 30, now - idle, subscription],
            )?;
            if let Some(token) = token {
                store.execute(
                    "INSERT INTO sessions (hash, device, used) VALUES (?1, ?2, ?3)",
                    params![STANDARD.encode(Sha256::digest(token)), id, now],
                )?;
            }
        }
        Ok(())
    }

    fn known_device(&self) -> Result<Uuid> {
        let query = "SELECT id FROM devices WHERE name = 'Laptop'";
        Ok(self.store()?.query_row(query, [], |row| row.get(0))?)
    }
}

async fn free_port() -> Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0").await?.local_addr()?.port())
}

struct Server(Option<Runtime>);

impl Server {
    async fn start(dir: &Path, port: u16) -> Result<Self> {
        let settings = psst_server::Settings::read(&dir.join("server.toml"))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        runtime
            .spawn(async move {
                let listener = TcpListener::bind(("127.0.0.1", port)).await?;
                tokio::spawn(async move {
                    if let Err(error) = psst_server::serve(settings, listener).await {
                        eprintln!("the server stopped: {error:#}");
                    }
                });
                anyhow::Ok(())
            })
            .await??;
        Ok(Self(Some(runtime)))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

struct Failure(anyhow::Error);

impl<E: Into<anyhow::Error>> From<E> for Failure {
    fn from(error: E) -> Self {
        Self(error.into())
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (StatusCode::INTERNAL_SERVER_ERROR, format!("{:#}", self.0)).into_response()
    }
}

const PAGES: [(&str, &str); 11] = [
    ("Home", "/"),
    ("Topics", "/topics"),
    ("Topics, nothing matches", "/topics?text=nothing"),
    ("Timeline", "/timeline"),
    ("Timeline, everything", "/timeline?level=debug"),
    ("Topic asking a question", "/topic/laptop/drift"),
    ("Topic with a long body", "/topic/website/health%2Ffront"),
    ("Topic with a long history", "/topic/website/health%2Fapi"),
    ("Topic acknowledged", "/topic/nas/smart%2Fsdb"),
    ("Topic forgotten", "/topic/router/guests"),
    ("Settings", "/settings"),
];

async fn index(State(mock): State<Arc<Mock>>) -> Html<String> {
    let mut html = String::from(
        "<!doctype html><meta name=viewport content='width=device-width'><title>psst mock</title><style>body{font:16px/1.7 system-ui;margin:24px;color-scheme:dark;background:#131217;color:#f4efe6}a{color:#86a9d2;display:block}</style>",
    );
    for (who, title) in [
        ("acts", "A device that acts"),
        ("reads", "A device that only reads"),
    ] {
        html += &format!("<h2>{title}</h2>");
        for (name, path) in PAGES {
            html += &format!(
                "<a href='/as/{who}?to={}'>{name}</a>",
                path.replace('%', "%25").replace('?', "%3F")
            );
        }
        html += &format!("<a href='/as/{who}?quiet=1'>Home, all quiet</a>");
    }
    html +=
        "<h2>Outside</h2><a href='/as/login'>Session over</a><a href='/as/stranger'>New device</a>";
    html += "<h2>Live</h2>";
    for kind in ["info", "problem", "alert", "question"] {
        html += &format!("<a href='/send/{kind}'>Send: {kind}</a>");
    }
    html += "<a href='/server/down'>Stop the server</a><a href='/server/up'>Start the server</a>";
    html += &format!(
        "<p>The full app is on port {}, the quiet one on {}. Approve a code at /approve/CODE.</p>",
        mock.full.port, mock.quiet.port
    );
    Html(html)
}

async fn become_device(
    State(mock): State<Arc<Mock>>,
    extract::Path(who): extract::Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, Failure> {
    let world = if query.contains_key("quiet") {
        &mock.quiet
    } else {
        &mock.full
    };
    let (session, device) = match who.as_str() {
        "acts" => (ACTS, String::new()),
        "reads" => (READS, String::new()),
        "login" => ("", world.known_device()?.to_string()),
        _ => ("", String::new()),
    };
    let cookie = |name: &str, value: &str| {
        let age = if value.is_empty() { 0 } else { 86_400 };
        (
            header::SET_COOKIE,
            format!("{name}={value}; Path=/; Max-Age={age}; HttpOnly; SameSite=Lax"),
        )
    };
    let to = query.get("to").map_or("/", String::as_str);
    Ok((
        AppendHeaders([
            cookie("psst_session", session),
            cookie("psst_device", &device),
        ]),
        Redirect::to(&format!("http://localhost:{}{to}", world.port)),
    )
        .into_response())
}

fn home(mock: &Mock) -> Redirect {
    Redirect::to(&format!("http://localhost:{}/", mock.port))
}

async fn switch(
    State(mock): State<Arc<Mock>>,
    extract::Path(state): extract::Path<String>,
) -> Result<Redirect, Failure> {
    let mut server = mock.full.server.lock().await;
    *server = None;
    tokio::time::sleep(Duration::from_millis(200)).await;
    if state == "up" {
        *server = Some(Server::start(&mock.full.dir, mock.full.server_port).await?);
    }
    Ok(home(&mock))
}

async fn send(
    State(mock): State<Arc<Mock>>,
    extract::Path(kind): extract::Path<String>,
) -> Result<Redirect, Failure> {
    let sent = data::live(&kind).context("send info, problem, alert or question")?;
    mock.full.send(vec![sent]).await?;
    Ok(home(&mock))
}

async fn approve(
    State(mock): State<Arc<Mock>>,
    extract::Path(code): extract::Path<String>,
) -> Result<String, Failure> {
    let output = Command::new(&mock.full.web)
        .arg("--settings")
        .arg(mock.full.dir.join("web.toml"))
        .args(["approve", &code])
        .output()
        .await?;
    let said = if output.status.success() {
        output.stdout
    } else {
        output.stderr
    };
    Ok(String::from_utf8(said)?)
}
