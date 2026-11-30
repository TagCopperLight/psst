use std::process::Stdio;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use psst_protocol::Level;
use tokio::{io::AsyncWriteExt, process::Command};

#[derive(Debug, PartialEq)]
pub struct Report {
    pub level: Level,
    pub key: Option<String>,
    pub summary: String,
    pub body: Option<String>,
    pub due: Option<Timestamp>,
}

impl Report {
    pub fn new(level: Level, key: Option<String>, summary: String) -> Self {
        Self {
            level,
            key,
            summary,
            body: None,
            due: None,
        }
    }
}

pub async fn send(report: &Report) -> Result<()> {
    let mut snitch = Command::new("snitch");
    snitch.args(["send", "--level", report.level.into()]);
    if let Some(key) = &report.key {
        snitch.args(["--key", key]);
    }
    if let Some(due) = report.due {
        let seconds = due.duration_since(Timestamp::now()).as_secs().max(0);
        snitch.arg("--due-in").arg(format!("{seconds}s"));
    }
    if report.body.is_some() {
        snitch.args(["--body", "-"]).stdin(Stdio::piped());
    }
    let mut child = snitch
        .arg("--")
        .arg(&report.summary)
        .spawn()
        .context("running snitch send")?;
    if let Some(body) = &report.body {
        let mut stdin = child.stdin.take().context("no stdin")?;
        stdin.write_all(body.as_bytes()).await?;
    }
    let status = child.wait().await?;
    if !status.success() {
        bail!("snitch send ended with {status}");
    }
    Ok(())
}
