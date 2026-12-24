use jiff::{SignedDuration, Timestamp};
use psst_protocol::{Body, Form, Item, Level, Message};
use uuid::Uuid;

pub const SOURCES: [&str; 8] = [
    "laptop",
    "nas",
    "router",
    "website",
    "ci",
    "backups",
    "家里的服务器",
    "a-source-with-a-rather-long-name",
];

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

pub struct Sent {
    pub source: &'static str,
    pub message: Message,
}

pub struct TopicId {
    pub source: &'static str,
    pub key: &'static str,
}

pub const ACKNOWLEDGED: [TopicId; 4] = [
    TopicId {
        source: "nas",
        key: "smart/sdb",
    },
    TopicId {
        source: "laptop",
        key: "units/fingerprint.service",
    },
    TopicId {
        source: "website",
        key: "certificate",
    },
    TopicId {
        source: "ci",
        key: "main/nightly",
    },
];

pub const FORGOTTEN: TopicId = TopicId {
    source: "router",
    key: "guests",
};

pub fn ago(seconds: i64) -> Timestamp {
    Timestamp::now() - SignedDuration::from_secs(seconds)
}

fn ahead(seconds: i64) -> Timestamp {
    ago(-seconds)
}

fn news(source: &'static str, level: Level, age: i64, summary: impl Into<String>) -> Sent {
    let mut message = Message::new(level, summary);
    message.id = Uuid::now_v7();
    message.time = ago(age);
    Sent { source, message }
}

impl Sent {
    fn on(mut self, key: &str) -> Self {
        self.message.key = Some(key.into());
        self
    }

    fn due(mut self, seconds: i64) -> Self {
        self.message.due = Some(ahead(seconds));
        self
    }

    fn body(mut self, media_type: &str, data: impl Into<Vec<u8>>) -> Self {
        self.message.body = Some(Body {
            media_type: media_type.into(),
            data: data.into(),
        });
        self
    }

    fn asks(mut self, items: &[(&str, &[&str])], expires: Option<i64>) -> Self {
        self.message.form = Some(Form {
            items: items
                .iter()
                .map(|(label, choices)| Item {
                    label: (*label).into(),
                    choices: choices.iter().map(|choice| (*choice).into()).collect(),
                })
                .collect(),
            expires: expires.map(ahead),
        });
        self
    }
}

const DIFF: &str = "--- a/etc/hosts\n+++ b/etc/hosts\n@@ -1,4 +1,5 @@ local names\n 127.0.0.1 localhost\n-192.168.1.20 nas\n+192.168.1.21 nas\n+192.168.1.22 printer\n ::1 localhost\n # end\n--- a/etc/ssh/sshd_config\n+++ b/etc/ssh/sshd_config\n@@ -31,3 +31,3 @@ Match all\n PermitRootLogin no\n-PasswordAuthentication yes\n+PasswordAuthentication no\n AllowUsers me a-user-with-a-very-long-name-that-has-to-wrap-somewhere-on-a-narrow-screen\n";

pub fn journal(lines: usize) -> String {
    (0..lines)
        .map(|line| {
            format!(
                "Dec {:02} {:02}:{:02}:{:02} nas nginx[{}]: upstream timed out (110: Connection timed out) while reading response header, request {line}\n",
                1 + line / 400 % 28,
                line / 60 % 24,
                line % 60,
                line * 7 % 60,
                1000 + line % 9,
            )
        })
        .collect()
}

fn questions() -> Vec<Sent> {
    vec![
        news(
            "laptop",
            Level::Warn,
            12 * MINUTE,
            "2 configuration files changed outside the repository",
        )
        .on("drift")
        .body("text/x-diff", DIFF)
        .asks(
            &[
                ("/etc/hosts", &["apply", "revert"]),
                (
                    "/etc/ssh/sshd_config",
                    &["apply", "revert", "ask me again tomorrow"],
                ),
            ],
            None,
        ),
        news(
            "ci",
            Level::Info,
            3 * MINUTE,
            "Deploy v4.2.0 to production?",
        )
        .asks(&[("Deploy", &["yes", "no"])], Some(25 * MINUTE)),
        news(
            "backups",
            Level::Error,
            5 * HOUR,
            "The repository is locked by a run that stopped 5 hours ago. Unlock it?",
        )
        .on("repository/lock")
        .asks(
            &[(
                "Lock",
                &[
                    "unlock",
                    "wait an hour",
                    "wait a day",
                    "stop the backups",
                    "leave it",
                ],
            )],
            Some(3 * DAY),
        ),
    ]
}

fn problems() -> Vec<Sent> {
    vec![
        news("nas", Level::Info, 9 * DAY, "/ is 61% full").on("disk/root"),
        news("nas", Level::Warn, 2 * DAY, "/ is 86% full").on("disk/root"),
        news("nas", Level::Error, 40 * MINUTE, "/ is 97% full, 3.1 GB left")
            .on("disk/root")
            .body("text/plain", "Filesystem  Size  Used Avail Use%\n/dev/sda2   110G  107G  3.1G  97%\n"),
        news("nas", Level::Info, 41 * MINUTE, "/srv is 40% full").on("disk/srv"),
        news("nas", Level::Info, 42 * MINUTE, "/boot is 12% full").on("disk/boot"),
        news("nas", Level::Warn, 6 * DAY, "sdb has 8 reallocated sectors").on("smart/sdb"),
        news("nas", Level::Info, 6 * DAY, "sda is healthy").on("smart/sda"),
        news("website", Level::Error, 7 * MINUTE, "https://example.com/a/very/long/path/that/never/seems/to/end?with=parameters answered 502 four times in a row, and the health check gave up waiting for the upstream to come back")
            .on("health/front")
            .body("text/plain", journal(400)),
        news("website", Level::Warn, 20 * DAY, "The certificate expires in 9 days").on("certificate"),
        news("laptop", Level::Warn, 3 * DAY, "fingerprint.service failed: libopencv_core.so.410 not found")
            .on("units/fingerprint.service")
            .body("text/plain", journal(12)),
        news("laptop", Level::Info, 2 * DAY, "bluetooth.service recovered").on("units/bluetooth.service"),
        news("ci", Level::Error, 11 * DAY, "Nightly build failed on 3 of 12 targets").on("main/nightly"),
        news("backups", Level::Info, 26 * HOUR, "Backed up 12.4 GB in 3 minutes")
            .on("nightly/documents")
            .due(-20 * MINUTE),
        news("backups", Level::Info, 3 * HOUR, "Backed up 1.1 GB in 40 seconds")
            .on("nightly/photos")
            .due(21 * HOUR),
        news("a-source-with-a-rather-long-name", Level::Warn, 90 * MINUTE, "Something with a long key needs attention")
            .on("a/key/with/many/segments/and-a-last-segment-that-goes-on-and-on"),
        news("家里的服务器", Level::Warn, 4 * HOUR, "磁盘温度过高：当前 58°C，请检查风扇是否正常工作").on("温度/磁盘"),
        news("家里的服务器", Level::Info, 5 * HOUR, "تم النسخ الاحتياطي بنجاح").on("rtl"),
        news("router", Level::Info, DAY, "3 guests connected").on("guests"),
        news("router", Level::Debug, 10 * MINUTE, "42 devices connected").on("clients"),
    ]
}

fn alerts(photo: &[u8], picture: &[u8]) -> Vec<Sent> {
    let mut out: Vec<Sent> = (0..5)
        .map(|again| {
            news(
                "router",
                Level::Warn,
                2 * HOUR + again * 4 * MINUTE,
                "The uplink dropped for a few seconds",
            )
        })
        .collect();
    out.extend([
        news(
            "laptop",
            Level::Error,
            30 * MINUTE,
            "kernel: BTRFS error (device nvme0n1p6): parent transid verify failed",
        )
        .body("text/plain", journal(30)),
        news(
            "website",
            Level::Warn,
            6 * HOUR,
            "Screenshot differs from the last release",
        )
        .body("image/png", photo),
        news("ci", Level::Info, 8 * HOUR, "Release artwork is ready").body("image/png", picture),
        news("ci", Level::Info, 9 * HOUR, "Packaged psst 4.2.0")
            .body("application/gzip", vec![31; 4096]),
        news(
            "laptop",
            Level::Info,
            10 * HOUR,
            "System updated: 48 packages",
        )
        .body("text/x-diff", DIFF.repeat(12)),
    ]);
    out
}

fn past() -> Vec<Sent> {
    let mut out = Vec::new();
    for hour in 0..30 * 24 {
        let age = hour * HOUR + 17 * MINUTE;
        let level = match hour % 97 {
            13 => Level::Error,
            31 | 32 => Level::Warn,
            _ => Level::Info,
        };
        let summary = match level {
            Level::Info => format!("Answered in {} ms", 80 + hour * 37 % 190),
            _ => format!("Timed out {} times", 2 + hour % 5),
        };
        if hour % 3 == 0 || level != Level::Info {
            out.push(news("website", level, age + DAY, summary).on("health/api"));
        }
        if hour % 4 == 0 {
            out.push(
                news(
                    "ci",
                    Level::Info,
                    age,
                    format!("Build {} passed", 4000 - hour),
                )
                .on(match hour % 12 {
                    0 => "main/tests",
                    4 => "main/lint",
                    _ => "pull/tests",
                }),
            );
        }
        if hour % 24 == 5 {
            out.push(
                news("laptop", Level::Info, age, "Updated the package list").body(
                    "text/plain",
                    journal(usize::try_from(hour % 7).unwrap_or(0) + 1),
                ),
            );
        }
        if hour % 24 == 9 {
            out.push(news("nas", Level::Debug, age, "Scrubbed 1 of 4 disks"));
        }
    }
    for container in 0..24 {
        out.push(
            news(
                "nas",
                Level::Info,
                (container + 2) * HOUR,
                format!("Container up for {} days", container + 1),
            )
            .on(&format!("containers/service-{container:02}")),
        );
    }
    out
}

pub fn full(photo: &[u8], picture: &[u8]) -> Vec<Sent> {
    let mut out = questions();
    out.extend(problems());
    out.extend(alerts(photo, picture));
    out.extend(past());
    out.sort_by_key(|sent| sent.message.time);
    out
}

pub fn quiet() -> Vec<Sent> {
    vec![
        news("nas", Level::Info, HOUR, "/ is 61% full").on("disk/root"),
        news(
            "backups",
            Level::Info,
            2 * HOUR,
            "Backed up 1.1 GB in 40 seconds",
        )
        .on("nightly/photos")
        .due(22 * HOUR),
    ]
}

pub fn live(kind: &str) -> Option<Sent> {
    Some(match kind {
        "info" => news("nas", Level::Info, 0, "/ is 55% full").on("disk/root"),
        "problem" => news("nas", Level::Error, 0, "/ is 99% full").on("disk/root"),
        "alert" => news(
            "router",
            Level::Warn,
            0,
            "The uplink dropped for a few seconds",
        ),
        "question" => news("ci", Level::Info, 0, "Deploy v4.3.0 to production?")
            .asks(&[("Deploy", &["yes", "no"])], Some(10 * MINUTE)),
        _ => return None,
    })
}
