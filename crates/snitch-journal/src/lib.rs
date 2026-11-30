use std::collections::HashSet;

use psst_protocol::Level;
use serde::Deserialize;
use serde_json::{Map, Value};
use snitch_script::Report;

pub const UNIT_FAILED: &str = "d9b373ed55a64feb8242e02dbe79a49c";
pub const UNIT_STARTED: &str = "39f53479d3a045ac8e11786248231fbf";
pub const UNIT_SUCCEEDED: &str = "7ad2d189f7e94e70a38c781354912448";

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default, rename = "program")]
    pub programs: Vec<Program>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub identifier: String,
    #[serde(default)]
    pub key: Vec<String>,
}

pub struct Journal {
    programs: Vec<Program>,
    failed: HashSet<String>,
}

pub struct Entry {
    pub report: Report,
    pub unit: Option<String>,
}

impl Journal {
    pub fn new(programs: Vec<Program>, failed: HashSet<String>) -> Self {
        Self { programs, failed }
    }

    pub fn failed(&self) -> impl Iterator<Item = Report> {
        self.failed
            .iter()
            .map(|unit| unit_report(unit, Level::Error, format!("{unit} is failed")))
    }

    pub fn read(&mut self, entry: &Map<String, Value>) -> Option<Entry> {
        let field = |name: &str| text(entry.get(name)?);
        if let Some(unit) = field("UNIT") {
            let succeeded = match field("MESSAGE_ID").as_deref() {
                Some(UNIT_FAILED) => false,
                Some(UNIT_SUCCEEDED) => true,
                Some(UNIT_STARTED) if field("JOB_RESULT").as_deref() == Some("done") => true,
                _ => return None,
            };
            let summary = if succeeded {
                if !self.failed.remove(&unit) {
                    return None;
                }
                format!("{unit} succeeded")
            } else {
                self.failed.insert(unit.clone());
                let result = field("UNIT_RESULT").unwrap_or_else(|| "failed".into());
                format!("{unit} failed: {result}")
            };
            let level = if succeeded { Level::Info } else { Level::Error };
            return Some(Entry {
                report: unit_report(&unit, level, summary),
                unit: Some(unit),
            });
        }
        let identifier = field("SYSLOG_IDENTIFIER")?;
        let program = self.programs.iter().find(|p| p.identifier == identifier)?;
        let text = field("MESSAGE")?;
        let key = match program.key.is_empty() {
            true => None,
            false => {
                let parts: Option<Vec<String>> =
                    program.key.iter().map(|name| field(name)).collect();
                Some(format!("{identifier}/{}", parts?.join("/")))
            }
        };
        let mut report = Report::new(level(field("PRIORITY").as_deref()), key, first_line(&text));
        report.body = text.contains('\n').then_some(text);
        Some(Entry { report, unit: None })
    }
}

fn unit_report(unit: &str, level: Level, summary: String) -> Report {
    Report::new(level, Some(format!("units/{unit}")), summary)
}

pub fn level(priority: Option<&str>) -> Level {
    match priority.and_then(|p| p.parse::<u8>().ok()) {
        Some(7) => Level::Debug,
        Some(5..=6) | None => Level::Info,
        Some(4) => Level::Warn,
        Some(_) => Level::Error,
    }
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("(empty)");
    line.trim().to_string()
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Array(bytes) => {
            let bytes: Option<Vec<u8>> =
                bytes.iter().map(|b| b.as_u64()?.try_into().ok()).collect();
            Some(String::from_utf8_lossy(&bytes?).into_owned())
        }
        _ => None,
    }
}
