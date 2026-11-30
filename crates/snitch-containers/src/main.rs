use std::process::Stdio;

use anyhow::{Context, Result, bail};
use snitch_containers::{Containers, Event};
use snitch_script::send;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    time::{Instant, sleep_until},
};

#[tokio::main]
async fn main() -> Result<()> {
    let mut events = Command::new("docker")
        .args([
            "events",
            "--filter",
            "type=container",
            "--format",
            "{{json .}}",
        ])
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("running docker events")?;
    let mut lines = BufReader::new(events.stdout.take().context("no docker output")?).lines();
    let mut containers = Containers::default();
    loop {
        let settled = containers.next_settled();
        tokio::select! {
            line = lines.next_line() => {
                let Some(line) = line? else { break };
                let event: Event = serde_json::from_str(&line)?;
                if let Some(report) = containers.read(&event, Instant::now()) {
                    send(&report).await?;
                }
            }
            () = async { sleep_until(settled.expect("a deadline")).await }, if settled.is_some() => {
                for report in containers.settle(Instant::now()) {
                    send(&report).await?;
                }
            }
        }
    }
    bail!("docker events stopped: {}", events.wait().await?)
}
