mod command;
mod daemon;
mod schedule;
mod settings;
mod state;
mod upstream;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use jiff::{SignedDuration, Span, SpanRelativeTo, Timestamp};
use psst_protocol::{Body, Form, Level, Message};
use tokio::io::AsyncReadExt;

use crate::command::{Command as Call, Response, call};

#[derive(Parser)]
#[command(
    name = "snitch",
    about = "Speak to psst for programs that don't know it"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Run the snitch and the scripts its settings list")]
    Serve { settings: PathBuf },
    #[command(about = "Send a message, from a script the snitch started")]
    Send {
        summary: String,
        #[command(flatten)]
        draft: Draft,
        #[arg(
            long,
            help = "The topic, under one the script's settings list; none makes a note"
        )]
        key: Option<String>,
        #[arg(long, value_parser = duration, help = "When the next message on the key should come, like 25h")]
        due_in: Option<SignedDuration>,
    },
    #[command(about = "Ask a question, with its form as JSON, from a script the snitch started")]
    Ask {
        summary: String,
        #[command(flatten)]
        draft: Draft,
        #[arg(
            long,
            help = "The topic, under one the script's settings list: a newer question on it replaces this one"
        )]
        key: String,
        #[arg(long, help = "File holding the form, or - for stdin")]
        form: PathBuf,
        #[arg(long, value_parser = duration, help = "When the question stops counting, like 3d")]
        expires_in: Option<SignedDuration>,
        #[arg(long, help = "Wait for the outcome and print it as JSON")]
        wait: bool,
    },
}

#[derive(clap::Args)]
struct Draft {
    #[arg(long, default_value = "info")]
    level: Level,
    #[arg(long, help = "File holding the body, or - for stdin")]
    body: Option<PathBuf>,
    #[arg(
        long = "type",
        default_value = "text/plain",
        help = "The body's media type"
    )]
    media_type: String,
}

impl Draft {
    async fn message(self, summary: String, key: Option<String>) -> Result<Message> {
        let mut message = Message::new(self.level, summary);
        message.key = key;
        if let Some(path) = self.body {
            message.body = Some(Body {
                media_type: self.media_type,
                data: read(&path).await?,
            });
        }
        Ok(message)
    }
}

async fn read(path: &PathBuf) -> Result<Vec<u8>> {
    if path.as_os_str() == "-" {
        let mut data = Vec::new();
        tokio::io::stdin().read_to_end(&mut data).await?;
        return Ok(data);
    }
    tokio::fs::read(path)
        .await
        .with_context(|| format!("reading {}", path.display()))
}

fn duration(text: &str) -> Result<SignedDuration> {
    Ok(text
        .parse::<Span>()?
        .to_duration(SpanRelativeTo::days_are_24_hours())?)
}

fn after(duration: Option<SignedDuration>) -> Option<Timestamp> {
    duration.map(|duration| Timestamp::now() + duration)
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Serve { settings } => daemon::serve(settings::Settings::read(&settings)?).await,
        Command::Send {
            summary,
            draft,
            key,
            due_in,
        } => {
            let mut message = draft.message(summary, key).await?;
            message.due = after(due_in);
            call(Call::Send { message }).await?;
            Ok(())
        }
        Command::Ask {
            summary,
            draft,
            key,
            form,
            expires_in,
            wait,
        } => {
            let mut message = draft.message(summary, Some(key)).await?;
            let mut form: Form =
                serde_json::from_slice(&read(&form).await?).context("reading the form")?;
            form.expires = after(expires_in);
            message.form = Some(form);
            if let Response::Answered { outcome } = call(Call::Ask { message, wait }).await? {
                println!("{}", serde_json::to_string(&outcome)?);
            }
            Ok(())
        }
    }
}
