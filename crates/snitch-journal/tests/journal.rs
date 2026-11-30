use std::collections::HashSet;

use psst_protocol::Level;
use serde_json::{Map, Value};
use snitch_journal::{Journal, Program, UNIT_FAILED, UNIT_STARTED, UNIT_SUCCEEDED, level};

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
    Journal::new(programs, HashSet::new())
}

#[test]
fn a_failed_unit_stays_an_error_until_it_succeeds() {
    let mut journal = journal();
    let failed = entry(&[
        ("UNIT", "backup.service"),
        ("MESSAGE_ID", UNIT_FAILED),
        ("UNIT_RESULT", "exit-code"),
    ]);
    let read = journal.read(&failed).unwrap();
    assert_eq!(read.report.level, Level::Error);
    assert_eq!(read.report.key.as_deref(), Some("units/backup.service"));
    assert_eq!(read.unit.as_deref(), Some("backup.service"));

    let other = entry(&[("UNIT", "other.service"), ("MESSAGE_ID", UNIT_SUCCEEDED)]);
    assert!(journal.read(&other).is_none());
    let back = entry(&[
        ("UNIT", "backup.service"),
        ("MESSAGE_ID", UNIT_STARTED),
        ("JOB_RESULT", "done"),
    ]);
    assert_eq!(journal.read(&back).unwrap().report.level, Level::Info);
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
    let report = journal.read(&line).unwrap().report;
    assert_eq!(
        (report.level, report.summary.as_str()),
        (Level::Warn, "slow")
    );
    assert_eq!(report.key.as_deref(), Some("restic/nas"));
    assert_eq!(report.body.as_deref(), Some("slow\nmore"));
    let unnamed = entry(&[("SYSLOG_IDENTIFIER", "sshd"), ("MESSAGE", "hi")]);
    assert!(journal.read(&unnamed).is_none());
}

#[test]
fn journal_priorities_become_levels() {
    use Level::*;
    let levels: Vec<Level> = ["7", "6", "5", "4", "3", "0"]
        .iter()
        .map(|p| level(Some(p)))
        .collect();
    assert_eq!(levels, [Debug, Info, Info, Warn, Error, Error]);
}
