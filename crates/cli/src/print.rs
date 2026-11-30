use anyhow::Result;
use jiff::{Timestamp, tz::TimeZone};
use psst_protocol::{End, Message, Outcome, Record, Topic};

pub fn topic(topic: &Topic) -> Result<String> {
    let state = topic.state.message()?;
    let mark = if topic.acknowledged { "✓" } else { " " };
    Ok(format!(
        "{mark} {:<5}  {}/{}  {}{}  {} ago",
        state.level,
        topic.source,
        topic.key,
        state.summary,
        signed_by(&topic.state),
        age(state.time),
    ))
}

pub fn record(record: &Record) -> Result<String> {
    let message = record.message()?;
    let time = message
        .time
        .to_zoned_datetime(TimeZone::system())
        .strftime("%Y-%m-%d %H:%M");
    let mut line = format!(
        "{time}  {:<5}  {}  {}{}",
        message.level,
        name(&record.source, &message),
        message.summary,
        signed_by(record),
    );
    if let Some(form) = &message.form {
        line += &format!("\n    question {}", message.id);
        for item in &form.items {
            line += &format!("\n    {}: {}", item.label, item.choices.join(" | "));
        }
    }
    Ok(line)
}

pub fn outcome(outcome: &Outcome) -> String {
    let how = match &outcome.end {
        End::Answered { choices } => format!("answered {}", choices.join(", ")),
        End::Replaced { by } => format!("replaced by {by}"),
        End::Expired => "expired".into(),
        End::Dismissed => "dismissed".into(),
    };
    format!("{} question {} {how}", outcome.source, outcome.question)
}

pub fn topic_change(topic: &Topic) -> Option<String> {
    let name = format!("{}/{}", topic.source, topic.key);
    if topic.forgotten {
        Some(format!("forgot {name}"))
    } else if topic.acknowledged {
        Some(format!("acknowledged {name}"))
    } else {
        None
    }
}

fn name(source: &str, message: &Message) -> String {
    match &message.key {
        Some(key) => format!("{source}/{key}"),
        None => source.into(),
    }
}

fn signed_by(record: &Record) -> String {
    if record.signer == record.source {
        String::new()
    } else {
        format!(" (from {})", record.signer)
    }
}

fn age(time: Timestamp) -> String {
    let seconds = Timestamp::now().duration_since(time).as_secs().max(0);
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}
