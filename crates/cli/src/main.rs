mod print;
mod settings;

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use psst_client::ViewClient;
use psst_protocol::{Event, Level, Reply, Request, read_key};
use uuid::Uuid;

use crate::settings::Settings;

#[derive(Parser)]
#[command(
    name = "psst",
    about = "Read and act on the messages a psst server gathers"
)]
struct Cli {
    #[arg(long, help = "Settings file [default: ~/.config/psst/cli.toml]")]
    settings: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "List every topic and its state")]
    Topics {
        #[arg(short = 'v', long = "body", help = "Print each message's body")]
        body: bool,
    },
    #[command(about = "Print messages and topic changes as they happen")]
    Watch {
        #[arg(short = 'v', long = "body", help = "Print each message's body")]
        body: bool,
    },
    #[command(about = "List messages, newest first, from every source or one")]
    History {
        source: Option<String>,
        key: Option<String>,
        #[arg(long, help = "Only messages at this level or above")]
        level: Option<Level>,
        #[arg(long, help = "Only messages whose summary or text body matches")]
        search: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: u32,
        #[arg(short = 'v', long = "body", help = "Print each message's body")]
        body: bool,
    },
    #[command(about = "Mark a topic as seen")]
    Ack { source: String, key: String },
    #[command(about = "Undo an ack, so the topic needs someone again")]
    Unack { source: String, key: String },
    #[command(about = "Hide a topic until its next message")]
    Forget { source: String, key: String },
    #[command(about = "List the questions waiting for an answer")]
    Questions,
    #[command(about = "Answer a question, with one choice per item")]
    Answer {
        source: String,
        question: Uuid,
        #[arg(required = true)]
        choices: Vec<String>,
    },
    #[command(about = "End a question without answering it")]
    Dismiss { source: String, question: Uuid },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let settings = Settings::read(cli.settings)?;
    let key = read_key(&settings.key)?;
    let mut view = ViewClient::connect(&settings.server, &settings.name, &key).await?;
    let (request, show_body) = match cli.command {
        Command::Topics { body } => (Request::Topics, body),
        Command::Watch { body } => loop {
            match view.next_event().await? {
                Event::Message(record) => println!("{}", print::record(&record, body)?),
                Event::Topic(topic) => {
                    if let Some(line) = print::topic_change(&topic) {
                        println!("{line}");
                    }
                }
                Event::Outcome(outcome) => println!("{}", print::outcome(&outcome)),
            }
        },
        Command::History {
            source,
            key,
            level,
            search,
            limit,
            body,
        } => (
            Request::History {
                source,
                key,
                level,
                text: search,
                before: None,
                limit,
            },
            body,
        ),
        Command::Ack { source, key } => (Request::Acknowledge { source, key }, false),
        Command::Unack { source, key } => (Request::Unacknowledge { source, key }, false),
        Command::Forget { source, key } => (Request::Forget { source, key }, false),
        Command::Questions => (Request::Questions, false),
        Command::Answer {
            source,
            question,
            choices,
        } => (
            Request::Answer {
                source,
                question,
                choices,
            },
            false,
        ),
        Command::Dismiss { source, question } => (Request::Dismiss { source, question }, false),
    };
    match view.request(request).await? {
        Reply::Topics { topics } => {
            for topic in &topics {
                println!("{}", print::topic(topic, show_body)?);
            }
        }
        Reply::Messages { messages } => {
            for record in &messages {
                println!("{}", print::record(record, show_body)?);
            }
        }
        Reply::Done => {}
        Reply::Activity { .. } => bail!("the server answered with activity no one asked for"),
        Reply::Failed { reason } => bail!(reason),
    }
    Ok(())
}
