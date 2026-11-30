use jiff::{SignedDuration, Timestamp};
use psst_client::ViewClient;
use psst_protocol::{Event, Level, Message, Reply, Request, Topic};

fn on_backup(level: Level) -> Message {
    let mut message = Message::new(level, "backup done");
    message.key = Some("backup".into());
    message
}

async fn next_topic(view: &mut ViewClient) -> Topic {
    loop {
        if let Event::Topic(topic) = view.next_event().await.unwrap() {
            return topic;
        }
    }
}

async fn topics(view: &mut ViewClient) -> Vec<Topic> {
    let Reply::Topics { topics } = view.request(Request::Topics).await.unwrap() else {
        panic!("no topics")
    };
    topics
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
    let search = Request::Search {
        query: "backup".into(),
        limit: 10,
    };
    assert_eq!(
        summaries(view.request(search).await.unwrap()),
        ["second backup", "first backup"]
    );
    let history = Request::History {
        source: "laptop".into(),
        key: None,
        before: None,
        limit: 2,
    };
    assert_eq!(
        summaries(view.request(history).await.unwrap()),
        ["disk full", "second backup"]
    );
    let broken = Request::Search {
        query: "\"unclosed".into(),
        limit: 10,
    };
    assert!(matches!(
        view.request(broken).await.unwrap(),
        Reply::Failed { .. }
    ));
}
