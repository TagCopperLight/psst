use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use psst_e2e::{messages, next_outcome, next_topic, on_key, question_on, topics};
use psst_protocol::{Body, End, Level, Request, SERVER};

fn hours(count: i64) -> SignedDuration {
    SignedDuration::from_hours(count)
}

fn acknowledge(key: &str) -> Request {
    Request::Acknowledge {
        source: "laptop".into(),
        key: key.into(),
    }
}

#[tokio::test]
async fn a_late_older_message_leaves_the_state() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    let newer = on_key(Level::Info, "backup");
    let mut older = on_key(Level::Error, "backup");
    older.time = newer.time - hours(1);
    source.send(&newer).await.unwrap();
    source.send(&older).await.unwrap();
    let mut view = server.view().await;
    assert_eq!(topics(&mut view).await[0].state.message().unwrap(), newer);
}

#[tokio::test]
async fn news_made_before_the_due_time_clears_an_overdue_error() {
    let server = psst_e2e::start().await;
    let mut view = server.view().await;
    let mut source = server.source().await;
    let now = Timestamp::now();
    let mut first = on_key(Level::Info, "backup");
    first.time = now - hours(2);
    first.due = Some(now - hours(1));
    source.send(&first).await.unwrap();
    next_topic(&mut view).await;
    let overdue = next_topic(&mut view).await;
    assert_eq!(overdue.state.signer, SERVER);
    assert!(
        overdue
            .state
            .message()
            .unwrap()
            .summary
            .starts_with("Overdue: nothing since")
    );

    let mut late = on_key(Level::Info, "backup");
    late.time = now - SignedDuration::from_mins(90);
    source.send(&late).await.unwrap();
    assert_eq!(next_topic(&mut view).await.state.message().unwrap(), late);
}

#[tokio::test]
async fn any_message_wakes_an_acknowledged_topic_by_default() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    source.send(&on_key(Level::Error, "backup")).await.unwrap();
    let mut view = server.view().await;
    view.request(acknowledge("backup")).await.unwrap();
    assert!(next_topic(&mut view).await.acknowledged);
    source.send(&on_key(Level::Debug, "backup")).await.unwrap();
    assert!(!next_topic(&mut view).await.acknowledged);
}

#[tokio::test]
async fn only_a_higher_level_than_acknowledged_wakes_when_set() {
    let server = psst_e2e::start_with("wake = \"higher\"").await;
    let mut source = server.source().await;
    source.send(&on_key(Level::Warn, "backup")).await.unwrap();
    let mut view = server.view().await;
    view.request(acknowledge("backup")).await.unwrap();
    next_topic(&mut view).await;
    source.send(&on_key(Level::Info, "backup")).await.unwrap();
    let mut warn = on_key(Level::Warn, "backup");
    warn.due = Some(Timestamp::now() + SignedDuration::from_millis(100));
    source.send(&warn).await.unwrap();
    assert!(next_topic(&mut view).await.acknowledged);
    assert!(next_topic(&mut view).await.acknowledged);
    let overdue = next_topic(&mut view).await;
    assert_eq!(overdue.state.signer, SERVER);
    assert!(!overdue.acknowledged);
}

#[tokio::test]
async fn a_forgotten_topic_dismisses_its_question_stops_waiting_and_comes_back_with_news() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    let mut news = on_key(Level::Info, "drift");
    news.due = Some(Timestamp::now() + SignedDuration::from_millis(200));
    source.send(&news).await.unwrap();
    let question = question_on("drift");
    source.send(&question).await.unwrap();
    let mut view = server.view().await;
    view.request(Request::Forget {
        source: "laptop".into(),
        key: "drift".into(),
    })
    .await
    .unwrap();
    let outcome = next_outcome(&mut view).await;
    assert_eq!(
        (outcome.question, outcome.end),
        (question.id, End::Dismissed)
    );
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(topics(&mut view).await.is_empty());
    let global = Request::History {
        source: None,
        key: None,
        level: None,
        text: None,
        before: None,
        limit: 10,
    };
    assert!(messages(&mut view, global.clone()).await.is_empty());
    let specific = Request::History {
        source: Some("laptop".into()),
        key: Some("drift".into()),
        level: None,
        text: None,
        before: None,
        limit: 10,
    };
    assert_eq!(messages(&mut view, specific).await.len(), 2);
    source.send(&on_key(Level::Info, "drift")).await.unwrap();
    assert_eq!(topics(&mut view).await.len(), 1);
    assert_eq!(messages(&mut view, global).await.len(), 3);
}

#[tokio::test]
async fn search_reads_summaries_and_text_bodies_only() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    let mut diff = on_key(Level::Info, "drift");
    diff.body = Some(Body {
        media_type: "text/x-diff".into(),
        data: b"+ kernel parameter".to_vec(),
    });
    let mut image = on_key(Level::Info, "screen");
    image.body = Some(Body {
        media_type: "image/png".into(),
        data: b"kernel".to_vec(),
    });
    source.send(&diff).await.unwrap();
    source.send(&image).await.unwrap();
    let mut view = server.view().await;
    let search = |query: &str| Request::History {
        source: None,
        key: None,
        level: None,
        text: Some(query.into()),
        before: None,
        limit: 10,
    };
    assert_eq!(messages(&mut view, search("kernel")).await, [diff]);
    assert_eq!(messages(&mut view, search("screen")).await, [image]);
}

#[tokio::test]
async fn a_newer_question_on_a_key_replaces_the_older_one_whatever_arrives_first() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    let mut view = server.view().await;
    let mut first = question_on("drift");
    first.time -= hours(1);
    let second = question_on("drift");
    let mut late = question_on("drift");
    late.time -= hours(2);
    for question in [&first, &second, &late] {
        source.send(question).await.unwrap();
    }
    let replaced = End::Replaced { by: second.id };
    let outcome = next_outcome(&mut view).await;
    assert_eq!(
        (outcome.question, outcome.end.clone()),
        (first.id, replaced.clone())
    );
    let outcome = next_outcome(&mut view).await;
    assert_eq!((outcome.question, outcome.end), (late.id, replaced));
    let open: Vec<_> = messages(&mut view, Request::Questions)
        .await
        .iter()
        .map(|q| q.id)
        .collect();
    assert_eq!(open, [second.id]);
}
