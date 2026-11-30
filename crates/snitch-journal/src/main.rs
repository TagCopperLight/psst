use std::{collections::HashSet, process::Stdio};

use anyhow::{Context, Result, bail};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Map, Value};
use snitch_journal::{Journal, Settings};
use snitch_script::send;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

const TIMER_MARGIN: SignedDuration = SignedDuration::from_hours(1);

#[tokio::main]
async fn main() -> Result<()> {
    let settings = match std::env::args_os().nth(1) {
        Some(path) => toml::from_str(
            &std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?,
        )?,
        None => Settings::default(),
    };
    let mut journal = Journal::new(settings.programs, failed_units().await?);
    for report in journal.failed() {
        send(&report).await?;
    }
    let mut follow = Command::new("journalctl")
        .args(["--follow", "--output=json", "--lines=0"])
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("running journalctl")?;
    let mut lines = BufReader::new(follow.stdout.take().context("no journal output")?).lines();
    while let Some(line) = lines.next_line().await? {
        let entry: Map<String, Value> = serde_json::from_str(&line)?;
        let Some(mut entry) = journal.read(&entry) else {
            continue;
        };
        if let Some(unit) = &entry.unit {
            entry.report.due = next_timer_run(unit).await?.map(|next| next + TIMER_MARGIN);
        }
        send(&entry.report).await?;
    }
    bail!("journalctl stopped: {}", follow.wait().await?)
}

async fn systemctl(args: &[&str]) -> Result<String> {
    let output = Command::new("systemctl").args(args).output().await?;
    if !output.status.success() {
        bail!(
            "systemctl {args:?}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8(output.stdout)?)
}

async fn failed_units() -> Result<HashSet<String>> {
    let listed = systemctl(&["list-units", "--state=failed", "--plain", "--no-legend"]).await?;
    Ok(listed
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(String::from)
        .collect())
}

async fn next_timer_run(unit: &str) -> Result<Option<Timestamp>> {
    let timers = systemctl(&["show", unit, "--property=TriggeredBy", "--value"]).await?;
    let Some(timer) = timers.split_whitespace().find(|t| t.ends_with(".timer")) else {
        return Ok(None);
    };
    let next = systemctl(&[
        "show",
        timer,
        "--property=NextElapseUSecRealtime",
        "--value",
        "--timestamp=unix",
    ])
    .await?;
    match next.trim().strip_prefix('@') {
        Some(seconds) => Ok(Some(Timestamp::from_second(seconds.parse()?)?)),
        None => Ok(None),
    }
}
