use std::process::Command;

use psst_e2e::TestServer;
use psst_protocol::{Level, Message};

fn psst(server: &TestServer, args: &[&str]) -> String {
    let settings = server.dir.path().join("cli.toml");
    std::fs::write(
        &settings,
        format!(
            "server = {:?}\nname = \"cli\"\nkey = \"cli.key\"\n",
            server.url
        ),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_psst"))
        .arg("--settings")
        .arg(&settings)
        .args(args)
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "psst {args:?} failed: {stderr}");
    String::from_utf8(output.stdout).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_acknowledges_and_forgets_topics() {
    let server = psst_e2e::start().await;
    let mut message = Message::new(Level::Error, "backup failed");
    message.key = Some("backup".into());
    server.source().await.send(&message).await.unwrap();

    let topics = psst(&server, &["topics"]);
    assert!(
        topics.starts_with("  error  laptop/backup  backup failed  "),
        "{topics}"
    );
    psst(&server, &["ack", "laptop", "backup"]);
    assert!(psst(&server, &["topics"]).starts_with("✓ error"));
    assert!(psst(&server, &["history", "laptop"]).contains("error  laptop/backup  backup failed"));
    assert!(psst(&server, &["search", "failed"]).contains("backup failed"));
    psst(&server, &["forget", "laptop", "backup"]);
    assert_eq!(psst(&server, &["topics"]), "");
}
