use std::{
    collections::{HashMap, VecDeque},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use psst_protocol::{Level, Message};
use serde::Deserialize;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    time::{Instant, sleep_until},
};

use crate::command::{Command as Call, call};

const LOOP_WINDOW: Duration = Duration::from_secs(300);
const LOOP_DEATHS: usize = 3;

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "Action")]
    action: String,
    #[serde(rename = "Actor")]
    actor: Actor,
}

#[derive(Deserialize)]
struct Actor {
    #[serde(rename = "Attributes")]
    attributes: HashMap<String, String>,
}

#[derive(Default)]
struct Container {
    deaths: VecDeque<Instant>,
    broken: bool,
    up_since: Option<Instant>,
}

#[derive(Default)]
struct Containers(HashMap<String, Container>);

pub async fn run() -> Result<()> {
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
                if let Some(message) = containers.read(&event, Instant::now()) {
                    send(message).await?;
                }
            }
            () = async { sleep_until(settled.expect("a deadline")).await }, if settled.is_some() => {
                for message in containers.settle(Instant::now()) {
                    send(message).await?;
                }
            }
        }
    }
    bail!("docker events stopped: {}", events.wait().await?)
}

impl Containers {
    fn read(&mut self, event: &Event, now: Instant) -> Option<Message> {
        let name = event.actor.attributes.get("name")?;
        let container = self.0.entry(name.clone()).or_default();
        let action = event.action.as_str();
        let (level, summary) = match action {
            "oom" => (Level::Error, format!("{name} ran out of memory")),
            "health_status: unhealthy" => (Level::Error, format!("{name} is unhealthy")),
            "health_status: healthy" if container.broken => {
                (Level::Info, format!("{name} is healthy"))
            }
            "die" => {
                container.up_since = None;
                container.deaths.push_back(now);
                while container
                    .deaths
                    .front()
                    .is_some_and(|death| now - *death > LOOP_WINDOW)
                {
                    container.deaths.pop_front();
                }
                if container.deaths.len() < LOOP_DEATHS {
                    return None;
                }
                (Level::Error, format!("{name} is restarting in a loop"))
            }
            "start" => {
                container.up_since = Some(now);
                return None;
            }
            _ => return None,
        };
        container.broken = level == Level::Error;
        Some(message(name, level, summary))
    }

    fn next_settled(&self) -> Option<Instant> {
        self.0
            .values()
            .filter(|container| container.broken)
            .filter_map(|container| container.up_since)
            .min()
            .map(|since| since + LOOP_WINDOW)
    }

    fn settle(&mut self, now: Instant) -> Vec<Message> {
        let mut settled = Vec::new();
        for (name, container) in &mut self.0 {
            if container.broken
                && container
                    .up_since
                    .is_some_and(|since| now - since >= LOOP_WINDOW)
            {
                container.broken = false;
                container.deaths.clear();
                settled.push(message(
                    name,
                    Level::Info,
                    format!("{name} is running again"),
                ));
            }
        }
        settled
    }
}

fn message(name: &str, level: Level, summary: String) -> Message {
    let mut message = Message::new(level, summary);
    message.key = Some(name.into());
    message
}

async fn send(message: Message) -> Result<()> {
    call(Call::Send { message }).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(action: &str) -> Event {
        let attributes = HashMap::from([("name".to_string(), "web".to_string())]);
        Event {
            action: action.into(),
            actor: Actor { attributes },
        }
    }

    #[test]
    fn three_quick_deaths_are_a_restart_loop_until_it_stays_up() {
        let mut containers = Containers::default();
        let start = Instant::now();
        assert!(containers.read(&event("die"), start).is_none());
        assert!(
            containers
                .read(&event("die"), start + Duration::from_secs(10))
                .is_none()
        );
        let looping = containers
            .read(&event("die"), start + Duration::from_secs(20))
            .unwrap();
        assert_eq!(
            (looping.level, looping.key.as_deref()),
            (Level::Error, Some("web"))
        );

        let up = start + Duration::from_secs(30);
        containers.read(&event("start"), up);
        assert_eq!(containers.next_settled(), Some(up + LOOP_WINDOW));
        let settled = containers.settle(up + LOOP_WINDOW);
        assert_eq!(settled[0].level, Level::Info);
        assert_eq!(containers.next_settled(), None);
    }

    #[test]
    fn health_turns_a_container_red_and_back() {
        let mut containers = Containers::default();
        let now = Instant::now();
        assert!(
            containers
                .read(&event("health_status: healthy"), now)
                .is_none()
        );
        assert_eq!(
            containers
                .read(&event("health_status: unhealthy"), now)
                .unwrap()
                .level,
            Level::Error
        );
        assert_eq!(
            containers
                .read(&event("health_status: healthy"), now)
                .unwrap()
                .level,
            Level::Info
        );
    }
}
