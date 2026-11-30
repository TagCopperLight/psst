mod print;
mod settings;

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use psst_client::ViewClient;
use psst_protocol::{Event, Reply, Request, read_key};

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
    Topics,
    #[command(about = "Print messages and topic changes as they happen")]
    Watch,
    #[command(about = "List a source's messages, newest first")]
    History {
        source: String,
        key: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    #[command(about = "Search messages, newest first")]
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    #[command(about = "Mark a topic as seen")]
    Ack { source: String, key: String },
    #[command(about = "Hide a topic until its next message")]
    Forget { source: String, key: String },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let settings = Settings::read(cli.settings)?;
    let key = read_key(&settings.key)?;
    let mut view = ViewClient::connect(&settings.server, &settings.name, &key).await?;
    let request = match cli.command {
        Command::Topics => Request::Topics,
        Command::Watch => loop {
            match view.next_event().await? {
                Event::Message(record) => println!("{}", print::record(&record)?),
                Event::Topic(topic) => {
                    if let Some(line) = print::topic_change(&topic) {
                        println!("{line}");
                    }
                }
            }
        },
        Command::History { source, key, limit } => Request::History {
            source,
            key,
            before: None,
            limit,
        },
        Command::Search { query, limit } => Request::Search { query, limit },
        Command::Ack { source, key } => Request::Acknowledge { source, key },
        Command::Forget { source, key } => Request::Forget { source, key },
    };
    match view.request(request).await? {
        Reply::Topics { topics } => {
            for topic in &topics {
                println!("{}", print::topic(topic)?);
            }
        }
        Reply::Messages { messages } => {
            for record in &messages {
                println!("{}", print::record(record)?);
            }
        }
        Reply::Done => {}
        Reply::Failed { reason } => bail!(reason),
    }
    Ok(())
}
