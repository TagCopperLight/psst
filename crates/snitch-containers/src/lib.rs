use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};

use psst_protocol::Level;
use serde::Deserialize;
use snitch_script::Report;
use tokio::time::Instant;

pub const LOOP_WINDOW: Duration = Duration::from_secs(300);
pub const LOOP_DEATHS: usize = 3;

#[derive(Deserialize)]
pub struct Event {
    #[serde(rename = "Action")]
    pub action: String,
    #[serde(rename = "Actor")]
    pub actor: Actor,
}

#[derive(Deserialize)]
pub struct Actor {
    #[serde(rename = "Attributes")]
    pub attributes: HashMap<String, String>,
}

#[derive(Default)]
struct Container {
    deaths: VecDeque<Instant>,
    broken: bool,
    up_since: Option<Instant>,
}

#[derive(Default)]
pub struct Containers(HashMap<String, Container>);

impl Containers {
    pub fn read(&mut self, event: &Event, now: Instant) -> Option<Report> {
        let name = event.actor.attributes.get("name")?;
        let container = self.0.entry(name.clone()).or_default();
        let (level, summary) = match event.action.as_str() {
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
        Some(Report::new(level, Some(name.clone()), summary))
    }

    pub fn next_settled(&self) -> Option<Instant> {
        self.0
            .values()
            .filter(|container| container.broken)
            .filter_map(|container| container.up_since)
            .min()
            .map(|since| since + LOOP_WINDOW)
    }

    pub fn settle(&mut self, now: Instant) -> Vec<Report> {
        let mut settled = Vec::new();
        for (name, container) in &mut self.0 {
            if container.broken
                && container
                    .up_since
                    .is_some_and(|since| now - since >= LOOP_WINDOW)
            {
                container.broken = false;
                container.deaths.clear();
                settled.push(Report::new(
                    Level::Info,
                    Some(name.clone()),
                    format!("{name} is running again"),
                ));
            }
        }
        settled
    }
}
