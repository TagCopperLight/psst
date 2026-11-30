use std::{collections::HashSet, path::PathBuf, process::Stdio};

use anyhow::{Context, Result, bail};
use jiff::{SignedDuration, Timestamp};
use psst_protocol::{Body, Level, Message};
use serde::Deserialize;
use serde_json::{Map, Value};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

use crate::command::{Command as Call, call};

const UNIT_FAILED: &str = "d9b373ed55a64feb8242e02dbe79a49c";
const UNIT_STARTED: &str = "39f53479d3a045ac8e11786248231fbf";
const UNIT_SUCCEEDED: &str = "7ad2d189f7e94e70a38c781354912448";
const TIMER_MARGIN: SignedDuration = SignedDuration::from_hours(1);

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(default, rename = "program")]
    programs: Vec<Program>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Program {
    identifier: String,
    #[serde(default)]
    key: Vec<String>,
}

struct Journal {
    programs: Vec<Program>,
    failed: HashSet<String>,
}

pub async fn run(settings: Option<PathBuf>) -> Result<()> {
    let settings = match settings {
        Some(path) => toml::from_str(
            &std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?,
        )?,
        None => Settings::default(),
    };
    let mut journal = Journal {
        programs: settings.programs,
        failed: failed_units().await?,
    };
    for unit in journal.failed.clone() {
        send(unit_message(
            &unit,
            Level::Error,
            format!("{unit} is failed"),
        ))
        .await?;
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
        let Some(mut report) = journal.read(&entry) else {
            continue;
        };
        if let Some(unit) = &report.unit {
            report.message.due = next_timer_run(unit).await?.map(|next| next + TIMER_MARGIN);
        }
        send(report.message).await?;
    }
    bail!("journalctl stopped: {}", follow.wait().await?)
}

struct Report {
    message: Message,
    unit: Option<String>,
}

impl Journal {
    fn read(&mut self, entry: &Map<String, Value>) -> Option<Report> {
        let field = |name: &str| text(entry.get(name)?);
        if let Some(unit) = field("UNIT") {
            let succeeded = match field("MESSAGE_ID").as_deref() {
                Some(UNIT_FAILED) => false,
                Some(UNIT_SUCCEEDED) => true,
                Some(UNIT_STARTED) if field("JOB_RESULT").as_deref() == Some("done") => true,
                _ => return None,
            };
            let report = |level, summary| {
                Some(Report {
                    message: unit_message(&unit, level, summary),
                    unit: Some(unit.clone()),
                })
            };
            if !succeeded {
                self.failed.insert(unit.clone());
                let result = field("UNIT_RESULT").unwrap_or_else(|| "failed".into());
                return report(Level::Error, format!("{unit} failed: {result}"));
            }
            if self.failed.remove(&unit) {
                return report(Level::Info, format!("{unit} succeeded"));
            }
            return None;
        }
        let identifier = field("SYSLOG_IDENTIFIER")?;
        let program = self.programs.iter().find(|p| p.identifier == identifier)?;
        let text = field("MESSAGE")?;
        let mut message = Message::new(level(field("PRIORITY").as_deref()), first_line(&text));
        if text.contains('\n') {
            message.body = Some(Body {
                media_type: "text/plain".into(),
                data: text.into_bytes(),
            });
        }
        if !program.key.is_empty() {
            let parts: Option<Vec<String>> = program.key.iter().map(|name| field(name)).collect();
            message.key = Some(format!("{identifier}/{}", parts?.join("/")));
        }
        Some(Report {
            message,
            unit: None,
        })
    }
}

fn unit_message(unit: &str, level: Level, summary: String) -> Message {
    let mut message = Message::new(level, summary);
    message.key = Some(format!("units/{unit}"));
    message
}

fn level(priority: Option<&str>) -> Level {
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

async fn send(message: Message) -> Result<()> {
    call(Call::Send { message }).await?;
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(fields: &[(&str, &str)]) -> Map<String, Value> {
        fields
            .iter()
            .map(|(k, v)| (k.to_string(), Value::from(*v)))
            .collect()
    }

    fn journal() -> Journal {
        let programs = vec![Program {
            identifier: "restic".into(),
            key: vec!["REPO".into()],
        }];
        Journal {
            programs,
            failed: HashSet::new(),
        }
    }

    #[test]
    fn a_failed_unit_stays_an_error_until_it_succeeds() {
        let mut journal = journal();
        let failed = entry(&[
            ("UNIT", "backup.service"),
            ("MESSAGE_ID", UNIT_FAILED),
            ("UNIT_RESULT", "exit-code"),
        ]);
        let report = journal.read(&failed).unwrap();
        assert_eq!(report.message.level, Level::Error);
        assert_eq!(report.message.key.as_deref(), Some("units/backup.service"));
        assert_eq!(report.unit.as_deref(), Some("backup.service"));

        let other = entry(&[("UNIT", "other.service"), ("MESSAGE_ID", UNIT_SUCCEEDED)]);
        assert!(journal.read(&other).is_none());
        let back = entry(&[
            ("UNIT", "backup.service"),
            ("MESSAGE_ID", UNIT_STARTED),
            ("JOB_RESULT", "done"),
        ]);
        assert_eq!(journal.read(&back).unwrap().message.level, Level::Info);
        assert!(journal.read(&back).is_none());
    }

    #[test]
    fn named_programs_report_with_their_key_fields() {
        let mut journal = journal();
        let line = entry(&[
            ("SYSLOG_IDENTIFIER", "restic"),
            ("PRIORITY", "4"),
            ("REPO", "nas"),
            ("MESSAGE", "slow\nmore"),
        ]);
        let message = journal.read(&line).unwrap().message;
        assert_eq!(
            (message.level, message.summary.as_str()),
            (Level::Warn, "slow")
        );
        assert_eq!(message.key.as_deref(), Some("restic/nas"));
        assert!(message.body.is_some());
        let unnamed = entry(&[("SYSLOG_IDENTIFIER", "sshd"), ("MESSAGE", "hi")]);
        assert!(journal.read(&unnamed).is_none());
    }

    #[test]
    fn journal_priorities_become_levels() {
        let levels: Vec<Level> = ["7", "6", "5", "4", "3", "0"]
            .iter()
            .map(|p| level(Some(p)))
            .collect();
        use Level::*;
        assert_eq!(levels, [Debug, Info, Info, Warn, Error, Error]);
    }
}
