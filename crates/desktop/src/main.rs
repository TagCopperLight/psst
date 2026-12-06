mod icon;
mod notify;
mod rules;
mod settings;
mod tray;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use anyhow::{Result, bail};
use clap::Parser;
use ksni::TrayMethods;
use psst_client::ViewClient;
use psst_protocol::{Event, Level, Message, Outcome, PrivateKey, Record, Reply, Request, Topic};
use tokio::sync::mpsc;
use uuid::Uuid;

use icon::AppIcon;
use notify::{Action, Alert, Notifier};
use rules::{
    Change, Rules, Seen, TopicNow, encode_segment, format_notification, topic_change, urgency,
};
use settings::Settings;
use tray::{PsstTray, Summary, TrayCommand};

const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(30);

#[derive(Parser)]
#[command(
    name = "psst-desktop",
    version,
    about = "Desktop notifications and tray for psst"
)]
struct Cli {
    #[arg(value_name = "SETTINGS")]
    settings: Option<PathBuf>,
}

struct State {
    rules: Rules,
    web: Option<String>,
    connected: bool,
    muted: bool,
    bootstrapped: bool,
    seen_topics: HashMap<(String, String), Seen>,
    seen_questions: HashMap<(String, Uuid), String>,
    open_topics: HashMap<(String, String), Level>,
}

enum Out {
    Show(Alert),
    Close(String),
}

impl State {
    fn new(rules: Rules, web: Option<String>) -> Self {
        Self {
            rules,
            web,
            connected: false,
            muted: false,
            bootstrapped: false,
            seen_topics: HashMap::new(),
            seen_questions: HashMap::new(),
            open_topics: HashMap::new(),
        }
    }

    fn summary(&self) -> Summary {
        let mut errors = 0;
        let mut warnings = 0;
        for level in self.open_topics.values() {
            match level {
                Level::Error => errors += 1,
                Level::Warn => warnings += 1,
                Level::Debug | Level::Info => {}
            }
        }
        Summary {
            connected: self.connected,
            questions: self.seen_questions.len(),
            errors,
            warnings,
            muted: self.muted,
        }
    }

    fn sync_questions(&mut self, open: &[Record], notify: bool) -> Result<Vec<Out>> {
        let mut out = Vec::new();
        let mut still_open = HashSet::new();
        for record in open {
            let message = record.message()?;
            still_open.insert((record.source.clone(), message.id));
            self.ask(record, &message, notify, &mut out);
        }
        let ended: Vec<_> = self
            .seen_questions
            .keys()
            .filter(|key| !still_open.contains(*key))
            .cloned()
            .collect();
        for key in ended {
            if let Some(tag) = self.seen_questions.remove(&key) {
                out.push(Out::Close(tag));
            }
        }
        Ok(out)
    }

    fn sync_topics(&mut self, topics: &[Topic], notify: bool) -> Result<Vec<Out>> {
        let mut out = Vec::new();
        let mut listed = HashSet::new();
        for topic in topics {
            listed.insert((topic.source.clone(), topic.key.clone()));
            self.handle_topic(topic, notify, &mut out)?;
        }
        let gone: Vec<_> = self
            .seen_topics
            .keys()
            .filter(|key| !listed.contains(*key))
            .cloned()
            .collect();
        for (source, key) in gone {
            self.seen_topics.remove(&(source.clone(), key.clone()));
            self.open_topics.remove(&(source.clone(), key.clone()));
            out.push(Out::Close(topic_tag(&source, &key)));
        }
        Ok(out)
    }

    fn handle_event(&mut self, event: &Event) -> Result<Vec<Out>> {
        let mut out = Vec::new();
        match event {
            Event::Message(record) => self.handle_message(record, &mut out)?,
            Event::Topic(topic) => self.handle_topic(topic, true, &mut out)?,
            Event::Outcome(outcome) => self.handle_outcome(outcome, &mut out),
        }
        Ok(out)
    }

    fn handle_message(&mut self, record: &Record, out: &mut Vec<Out>) -> Result<()> {
        let message = record.message()?;
        if message.form.is_some() {
            self.ask(record, &message, true, out);
        } else if message.key.is_none() {
            let lowest = self.rules.lowest(&record.source, None);
            if lowest.is_some_and(|lowest| message.level >= lowest) {
                let tag = format!("message:{}/{}", record.source, message.id);
                let url = self.url("/timeline");
                out.push(Out::Show(make_alert(
                    tag,
                    &message,
                    &record.source,
                    url,
                    None,
                )));
            }
        }
        Ok(())
    }

    fn handle_topic(&mut self, topic: &Topic, notify: bool, out: &mut Vec<Out>) -> Result<()> {
        let message = topic.state.message()?;
        let id = (topic.source.clone(), topic.key.clone());
        let now = TopicNow {
            seq: topic.state.seq,
            level: message.level,
            acknowledged: topic.acknowledged,
            forgotten: topic.forgotten,
            asks: message.form.is_some(),
        };
        let seen = self.seen_topics.get(&id).copied();
        let lowest = self.rules.lowest(&topic.source, Some(&topic.key));
        let tag = topic_tag(&topic.source, &topic.key);
        if notify {
            match topic_change(seen, &now, lowest) {
                Change::Notify => {
                    let path = format!(
                        "/topic/{}/{}",
                        encode_segment(&topic.source),
                        encode_segment(&topic.key)
                    );
                    let url = self.url(&path);
                    let ack = Some((topic.source.clone(), topic.key.clone()));
                    out.push(Out::Show(make_alert(
                        tag,
                        &message,
                        &topic.source,
                        url,
                        ack,
                    )));
                }
                Change::Close => out.push(Out::Close(tag)),
                Change::Nothing => {}
            }
        }
        if topic.forgotten {
            self.seen_topics.remove(&id);
            self.open_topics.remove(&id);
        } else {
            self.seen_topics.insert(
                id.clone(),
                Seen {
                    seq: now.seq,
                    level: now.level,
                    acknowledged: now.acknowledged,
                },
            );
            if !now.acknowledged && !now.asks && now.level >= Level::Warn {
                self.open_topics.insert(id, now.level);
            } else {
                self.open_topics.remove(&id);
            }
        }
        Ok(())
    }

    fn ask(&mut self, record: &Record, message: &Message, notify: bool, out: &mut Vec<Out>) {
        let (tag, path) = match &message.key {
            Some(key) => (
                topic_tag(&record.source, key),
                format!(
                    "/topic/{}/{}",
                    encode_segment(&record.source),
                    encode_segment(key)
                ),
            ),
            None => (
                format!("question:{}/{}", record.source, message.id),
                format!(
                    "/question/{}/{}",
                    encode_segment(&record.source),
                    message.id
                ),
            ),
        };
        let key = (record.source.clone(), message.id);
        let is_new = self.seen_questions.insert(key, tag.clone()).is_none();
        let muted = self
            .rules
            .lowest(&record.source, message.key.as_deref())
            .is_none();
        if notify && is_new && !muted {
            let url = self.url(&path);
            out.push(Out::Show(make_alert(
                tag,
                message,
                &record.source,
                url,
                None,
            )));
        }
    }

    fn handle_outcome(&mut self, outcome: &Outcome, out: &mut Vec<Out>) {
        let key = (outcome.source.clone(), outcome.question);
        if let Some(tag) = self.seen_questions.remove(&key) {
            out.push(Out::Close(tag));
        }
    }

    fn url(&self, path: &str) -> Option<String> {
        self.web.as_ref().map(|base| format!("{base}{path}"))
    }
}

fn topic_tag(source: &str, key: &str) -> String {
    format!("topic:{source}/{key}")
}

fn make_alert(
    tag: String,
    message: &Message,
    source: &str,
    url: Option<String>,
    ack: Option<(String, String)>,
) -> Alert {
    let (title, body) = format_notification(message, source);
    Alert {
        tag,
        title,
        body,
        urgency: urgency(message),
        url,
        ack,
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let settings = Settings::read(cli.settings)?;
    let key = PrivateKey::read_openssh_file(&settings.key)?;
    let icon = Arc::new(AppIcon::load());

    let (action_tx, mut action_rx) = mpsc::unbounded_channel();
    let notifier = match Notifier::connect(icon.clone(), action_tx).await {
        Ok(notifier) => Some(notifier),
        Err(error) => {
            eprintln!("could not connect to notification daemon: {error:#}");
            None
        }
    };

    let (tray_tx, mut tray_rx) = mpsc::unbounded_channel();
    let tray = PsstTray::new(icon, settings.web.is_some(), tray_tx);
    let tray_handle = match tray.spawn().await {
        Ok(handle) => Some(handle),
        Err(error) => {
            eprintln!("could not start system tray: {error:#}");
            None
        }
    };

    let mut state = State::new(settings.rules(), settings.web.clone());
    let mut wait = FIRST_WAIT;

    loop {
        let stop = run_session(
            &settings,
            &key,
            &mut state,
            notifier.as_ref(),
            tray_handle.as_ref(),
            &mut action_rx,
            &mut tray_rx,
            &mut wait,
        )
        .await;
        if stop {
            break;
        }
        state.connected = false;
        refresh_tray(tray_handle.as_ref(), &state).await;
        let pause = tokio::time::sleep(wait);
        tokio::pin!(pause);
        loop {
            tokio::select! {
                () = &mut pause => break,
                _ = tokio::signal::ctrl_c() => return Ok(()),
                Some(action) = action_rx.recv() => {
                    if let Action::Open(url) = action {
                        open_url(&url);
                    }
                }
                Some(cmd) = tray_rx.recv() => {
                    if handle_tray_command(cmd, &mut state, tray_handle.as_ref()).await {
                        return Ok(());
                    }
                }
            }
        }
        wait = (wait * 2).min(LONGEST_WAIT);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_session(
    settings: &Settings,
    key: &PrivateKey,
    state: &mut State,
    notifier: Option<&Notifier>,
    tray: Option<&ksni::Handle<PsstTray>>,
    action_rx: &mut mpsc::UnboundedReceiver<Action>,
    tray_rx: &mut mpsc::UnboundedReceiver<TrayCommand>,
    wait: &mut Duration,
) -> bool {
    let mut client = match ViewClient::connect(&settings.server, &settings.name, key).await {
        Ok(client) => client,
        Err(error) => {
            eprintln!("could not connect to server: {error:#}");
            return false;
        }
    };
    if let Err(error) = catch_up(&mut client, state, notifier).await {
        eprintln!("could not sync with server: {error:#}");
        return false;
    }
    state.connected = true;
    state.bootstrapped = true;
    *wait = FIRST_WAIT;
    refresh_tray(tray, state).await;

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return true,
            event = client.next_event() => {
                match event {
                    Ok(event) => {
                        match state.handle_event(&event) {
                            Ok(outputs) => deliver(notifier, state.muted, outputs).await,
                            Err(error) => eprintln!("could not process event: {error:#}"),
                        }
                        refresh_tray(tray, state).await;
                    }
                    Err(error) => {
                        eprintln!("lost the server: {error:#}");
                        return false;
                    }
                }
            }
            Some(action) = action_rx.recv() => {
                match action {
                    Action::Open(url) => open_url(&url),
                    Action::Acknowledge { source, key } => {
                        if let Err(error) = client.request(Request::Acknowledge { source, key }).await {
                            eprintln!("could not acknowledge topic: {error:#}");
                            return false;
                        }
                    }
                }
            }
            Some(cmd) = tray_rx.recv() => {
                if handle_tray_command(cmd, state, tray).await {
                    return true;
                }
            }
        }
    }
}

async fn catch_up(
    client: &mut ViewClient,
    state: &mut State,
    notifier: Option<&Notifier>,
) -> Result<()> {
    let notify = state.bootstrapped;
    let Reply::Messages { messages } = client.request(Request::Questions).await? else {
        bail!("expected questions from server");
    };
    let outputs = state.sync_questions(&messages, notify)?;
    deliver(notifier, state.muted, outputs).await;

    let Reply::Topics { topics } = client.request(Request::Topics).await? else {
        bail!("expected topics from server");
    };
    let outputs = state.sync_topics(&topics, notify)?;
    deliver(notifier, state.muted, outputs).await;
    Ok(())
}

async fn deliver(notifier: Option<&Notifier>, muted: bool, outputs: Vec<Out>) {
    let Some(notifier) = notifier else {
        return;
    };
    for out in outputs {
        let result = match out {
            Out::Show(alert) if !muted => notifier.show(alert).await,
            Out::Show(_) => Ok(()),
            Out::Close(tag) => notifier.close(&tag).await,
        };
        if let Err(error) = result {
            eprintln!("notification error: {error:#}");
        }
    }
}

async fn handle_tray_command(
    cmd: TrayCommand,
    state: &mut State,
    tray: Option<&ksni::Handle<PsstTray>>,
) -> bool {
    match cmd {
        TrayCommand::OpenHome => {
            if let Some(url) = &state.web {
                open_url(url);
            }
            false
        }
        TrayCommand::ToggleMute => {
            state.muted = !state.muted;
            refresh_tray(tray, state).await;
            false
        }
        TrayCommand::Quit => true,
    }
}

async fn refresh_tray(tray: Option<&ksni::Handle<PsstTray>>, state: &State) {
    let Some(tray) = tray else {
        return;
    };
    let summary = state.summary();
    let _ = tray
        .update(move |item| {
            item.summary = summary;
        })
        .await;
}

fn open_url(url: &str) {
    let _ = tokio::process::Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}
