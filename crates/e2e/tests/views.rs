use jiff::{SignedDuration, Timestamp};
use psst_client::ViewClient;
use psst_e2e::{messages, next_topic, on_key, topics};
use psst_protocol::{Event, Level, Message, Reply, Request};

fn on_backup(level: Level) -> Message {
    on_key(level, "backup")
}

#[tokio::test]
async fn refuses_a_view_whose_key_isnt_listed() {
    let server = psst_e2e::start().await;
    let error = ViewClient::connect(&server.url, "cli", &server.stranger)
        .await
        .err()
        .unwrap();
    assert!(format!("{error:#}").contains("bad signature"), "{error:#}");
}

#[tokio::test]
async fn sees_new_messages_and_topics_as_they_come() {
    let server = psst_e2e::start().await;
    let mut view = server.view().await;
    let message = on_backup(Level::Warn);
    server.source().await.send(&message).await.unwrap();
    let Event::Message(record) = view.next_event().await.unwrap() else {
        panic!("no message")
    };
    assert_eq!(record.message().unwrap(), message);
    let topic = next_topic(&mut view).await;
    assert_eq!(
        (topic.source.as_str(), topic.key.as_str()),
        ("laptop", "backup")
    );
    assert_eq!(topics(&mut view).await, [topic]);
}

#[tokio::test]
async fn an_acknowledgement_reaches_every_view() {
    let server = psst_e2e::start().await;
    server
        .source()
        .await
        .send(&on_backup(Level::Error))
        .await
        .unwrap();
    let (mut acting, mut watching) = (server.view().await, server.view().await);
    let acknowledge = Request::Acknowledge {
        source: "laptop".into(),
        key: "backup".into(),
    };
    assert_eq!(acting.request(acknowledge).await.unwrap(), Reply::Done);
    assert!(next_topic(&mut watching).await.acknowledged);
    let unknown = Request::Forget {
        source: "laptop".into(),
        key: "nope".into(),
    };
    assert!(matches!(
        acting.request(unknown).await.unwrap(),
        Reply::Failed { .. }
    ));
}

#[tokio::test]
async fn reports_a_topic_whose_due_time_passed() {
    let server = psst_e2e::start().await;
    let mut view = server.view().await;
    let mut message = on_backup(Level::Info);
    message.due = Some(Timestamp::now() + SignedDuration::from_millis(100));
    server.source().await.send(&message).await.unwrap();
    assert_eq!(next_topic(&mut view).await.state.signer, "laptop");
    let overdue = next_topic(&mut view).await;
    assert_eq!(overdue.state.signer, "server");
    assert_eq!(overdue.state.message().unwrap().level, Level::Error);
}

#[tokio::test]
async fn searches_and_pages_through_history() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    for summary in ["first backup", "second backup", "disk full"] {
        source
            .send(&Message::new(Level::Info, summary))
            .await
            .unwrap();
    }
    let mut view = server.view().await;
    let summaries = |reply: Reply| {
        let Reply::Messages { messages } = reply else {
            panic!("no messages")
        };
        messages
            .iter()
            .map(|record| record.message().unwrap().summary)
            .collect::<Vec<_>>()
    };
    let search = Request::History {
        source: None,
        key: None,
        level: None,
        text: Some("backup".into()),
        before: None,
        limit: 10,
    };
    assert_eq!(
        summaries(view.request(search).await.unwrap()),
        ["second backup", "first backup"]
    );
    let history = Request::History {
        source: Some("laptop".into()),
        key: None,
        level: None,
        text: None,
        before: None,
        limit: 2,
    };
    assert_eq!(
        summaries(view.request(history).await.unwrap()),
        ["disk full", "second backup"]
    );
    let broken = Request::History {
        source: None,
        key: None,
        level: None,
        text: Some("\"unclosed".into()),
        before: None,
        limit: 10,
    };
    assert!(matches!(
        view.request(broken).await.unwrap(),
        Reply::Failed { .. }
    ));
}

#[tokio::test]
async fn a_view_that_only_reads_cant_act() {
    let server = psst_e2e::start().await;
    server
        .source()
        .await
        .send(&on_backup(Level::Warn))
        .await
        .unwrap();
    let mut reader = ViewClient::connect(&server.url, "reader", &server.reader)
        .await
        .unwrap();
    assert_eq!(topics(&mut reader).await.len(), 1);
    let acknowledge = Request::Acknowledge {
        source: "laptop".into(),
        key: "backup".into(),
    };
    assert_eq!(
        reader.request(acknowledge).await.unwrap(),
        Reply::Failed {
            reason: "this view only reads".into()
        }
    );
    assert!(!topics(&mut reader).await[0].acknowledged);
}

#[tokio::test]
async fn filters_every_source_by_lowest_level() {
    let server = psst_e2e::start().await;
    let mut laptop = server.source().await;
    for level in Level::ALL {
        laptop
            .send(&Message::new(level, level.to_string()))
            .await
            .unwrap();
    }
    let mut stranger = server.source_as("stranger", &server.stranger).await;
    stranger
        .send(&Message::new(Level::Error, "intruder"))
        .await
        .unwrap();
    let mut view = server.view().await;
    let warnings = Request::History {
        source: None,
        key: None,
        level: Some(Level::Warn),
        text: None,
        before: None,
        limit: 10,
    };
    let found: Vec<_> = messages(&mut view, warnings)
        .await
        .into_iter()
        .map(|message| (message.level, message.summary))
        .collect();
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.contains(&(Level::Error, "error".into())));
    assert!(found.contains(&(Level::Warn, "warn".into())));
    assert!(found.iter().any(|(level, summary)| *level == Level::Warn
        && summary.starts_with("Dropped a message from \"stranger\"")));
}

#[tokio::test]
async fn lists_what_arrived_after_a_number_in_the_order_it_arrived() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    let first = Message::new(Level::Info, "first");
    let mut second = Message::new(Level::Info, "second");
    second.time = first.time - SignedDuration::from_hours(1);
    source.send(&first).await.unwrap();
    source.send(&second).await.unwrap();
    let mut view = server.view().await;
    let received = |after| Request::Received { after, limit: 10 };
    let Reply::Messages { messages: all } = view.request(received(0)).await.unwrap() else {
        panic!("no messages")
    };
    let summaries: Vec<_> = all
        .iter()
        .map(|record| record.message().unwrap().summary)
        .collect();
    assert_eq!(summaries, ["first", "second"]);
    assert_eq!(messages(&mut view, received(all[0].seq)).await, [second]);
}
