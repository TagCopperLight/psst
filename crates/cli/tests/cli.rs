use std::process::Command;

use psst_e2e::TestServer;
use psst_protocol::{End, Form, Item, Level, Message};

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
async fn lists_acknowledges_unacknowledges_and_forgets_topics() {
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
    psst(&server, &["unack", "laptop", "backup"]);
    assert!(psst(&server, &["topics"]).starts_with("  error"));
    psst(&server, &["ack", "laptop", "backup"]);
    assert!(psst(&server, &["history", "laptop"]).contains("error  laptop/backup  backup failed"));
    assert!(psst(&server, &["history", "--search", "failed"]).contains("backup failed"));
    psst(&server, &["forget", "laptop", "backup"]);
    assert_eq!(psst(&server, &["topics"]), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_and_answers_questions() {
    let server = psst_e2e::start().await;
    let mut question = Message::new(Level::Warn, "drift found");
    let choices = vec!["apply".into(), "revert".into()];
    question.form = Some(Form {
        items: vec![Item {
            label: "/etc/hosts".into(),
            choices,
        }],
        expires: None,
    });
    let mut source = server.source().await;
    source.send(&question).await.unwrap();

    let listed = psst(&server, &["questions"]);
    assert!(
        listed.contains(&format!(
            "question {}\n    /etc/hosts: apply | revert",
            question.id
        )),
        "{listed}"
    );
    psst(
        &server,
        &["answer", "laptop", &question.id.to_string(), "revert"],
    );
    assert_eq!(psst(&server, &["questions"]), "");
    source.subscribe().await.unwrap();
    let outcome = source.next_outcome().await.unwrap();
    assert_eq!(
        outcome.end,
        End::Answered {
            choices: vec!["revert".into()]
        }
    );
}
