use jiff::{SignedDuration, Timestamp};
use psst_client::ViewClient;
use psst_protocol::{End, Form, Item, Level, Message, Reply, Request};
use uuid::Uuid;

fn question(expires: Option<Timestamp>) -> Message {
    let mut message = Message::new(Level::Warn, "drift found");
    message.key = Some("drift".into());
    let choices = vec!["apply".into(), "revert".into()];
    message.form = Some(Form {
        items: vec![Item {
            label: "/etc/hosts".into(),
            choices,
        }],
        expires,
    });
    message
}

async fn open_questions(view: &mut ViewClient) -> Vec<Uuid> {
    let Reply::Messages { messages } = view.request(Request::Questions).await.unwrap() else {
        panic!("no questions")
    };
    messages
        .iter()
        .map(|record| record.message().unwrap().id)
        .collect()
}

#[tokio::test]
async fn an_answer_reaches_the_source_until_it_confirms() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    let asked = question(None);
    source.send(&asked).await.unwrap();
    let mut view = server.view().await;
    assert_eq!(open_questions(&mut view).await, [asked.id]);

    let answer = |choices: &[&str]| Request::Answer {
        source: "laptop".into(),
        question: asked.id,
        choices: choices.iter().map(|choice| choice.to_string()).collect(),
    };
    assert!(matches!(
        view.request(answer(&["maybe"])).await.unwrap(),
        Reply::Failed { .. }
    ));
    assert_eq!(view.request(answer(&["apply"])).await.unwrap(), Reply::Done);
    assert!(open_questions(&mut view).await.is_empty());
    assert!(matches!(
        view.request(answer(&["apply"])).await.unwrap(),
        Reply::Failed { .. }
    ));

    source.subscribe().await.unwrap();
    let outcome = source.next_outcome().await.unwrap();
    assert_eq!(
        outcome.end,
        End::Answered {
            choices: vec!["apply".into()]
        }
    );

    let mut again = server.source().await;
    again.subscribe().await.unwrap();
    assert_eq!(again.next_outcome().await.unwrap(), outcome);
    again.confirm(asked.id).await.unwrap();

    let next = question(None);
    again.send(&next).await.unwrap();
    let dismiss = Request::Dismiss {
        source: "laptop".into(),
        question: next.id,
    };
    view.request(dismiss).await.unwrap();
    let mut fresh = server.source().await;
    fresh.subscribe().await.unwrap();
    let pending = fresh.next_outcome().await.unwrap();
    assert_eq!((pending.question, pending.end), (next.id, End::Dismissed));
}

#[tokio::test]
async fn a_question_expires_on_time() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    source.subscribe().await.unwrap();
    let asked = question(Some(Timestamp::now() + SignedDuration::from_millis(100)));
    source.send(&asked).await.unwrap();
    let outcome = source.next_outcome().await.unwrap();
    assert_eq!((outcome.question, outcome.end), (asked.id, End::Expired));
}

#[tokio::test]
async fn a_source_only_trusts_outcomes_the_server_signed() {
    let server = psst_e2e::start().await;
    let mut source = psst_client::SourceClient::connect(
        &server.url,
        "laptop",
        server.laptop.clone(),
        server.stranger.public_key().clone(),
    )
    .await
    .unwrap();
    source.subscribe().await.unwrap();
    let asked = question(None);
    source.send(&asked).await.unwrap();
    let dismiss = Request::Dismiss {
        source: "laptop".into(),
        question: asked.id,
    };
    server.view().await.request(dismiss).await.unwrap();
    assert!(source.next_outcome().await.is_err());
}

#[tokio::test]
async fn a_forged_confirmation_removes_nothing() {
    let server = psst_e2e::start().await;
    let mut source = server.source().await;
    let asked = question(None);
    source.send(&asked).await.unwrap();
    let dismiss = Request::Dismiss {
        source: "laptop".into(),
        question: asked.id,
    };
    server.view().await.request(dismiss).await.unwrap();

    let mut forger = server.source_as("laptop", &server.stranger).await;
    assert!(forger.confirm(asked.id).await.is_err());
    let mut later = server.source().await;
    later.subscribe().await.unwrap();
    assert_eq!(later.next_outcome().await.unwrap().question, asked.id);
}
