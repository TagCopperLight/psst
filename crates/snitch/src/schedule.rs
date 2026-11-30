use anyhow::{Context, Result, ensure};
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use tokio::process::Command;

pub async fn next_run(when: &str, after: Timestamp) -> Result<Timestamp> {
    let output = Command::new("systemd-analyze")
        .arg("calendar")
        .arg(format!("--base-time=@{}", after.as_second()))
        .arg("--")
        .arg(when)
        .output()
        .await
        .context("running systemd-analyze")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    ensure!(
        output.status.success(),
        "{when:?} isn't a systemd calendar: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let utc = |prefix| {
        stdout
            .lines()
            .filter_map(|line| line.trim().strip_prefix(prefix))
            .find(|time: &&str| time.ends_with(" UTC"))
    };
    let line = utc("(in UTC): ")
        .or_else(|| utc("Next elapse: "))
        .with_context(|| format!("{when:?} never runs again"))?;
    let time = DateTime::strptime("%a %Y-%m-%d %H:%M:%S UTC", line)
        .with_context(|| format!("reading systemd-analyze's {line:?}"))?;
    Ok(time.to_zoned_datetime(TimeZone::UTC)?.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_systemds_next_elapse() {
        let after: Timestamp = "2026-11-30T12:00:00Z".parse().unwrap();
        let next = next_run("*-*-* 00/6:00:00 UTC", after).await.unwrap();
        assert_eq!(next, "2026-11-30T18:00:00Z".parse::<Timestamp>().unwrap());
        assert!(next_run("not a calendar", after).await.is_err());
    }
}
