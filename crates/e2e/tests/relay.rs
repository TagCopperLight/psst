use std::time::Duration;

use psst_client::ViewClient;
use psst_e2e::{messages, question_on};
use psst_protocol::{End, Level, Message, Reply, Request, SourceDown};
use uuid::Uuid;

fn question() -> Message {
    question_on("drift")
}

async fn history(view: &mut ViewClient) -> Vec<Uuid> {
    let request = Request::History {
        source: Some("laptop".into()),
        key: None,
        level: None,
        text: None,
        before: None,
        limit: 10,
    };
    messages(view, request).await.iter().map(|m| m.id).collect()
}

async fn until_in_history(view: &mut ViewClient, id: Uuid) {
    for _ in 0..50 {
        if history(view).await.contains(&id) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{id} never reached the server");
}

#[tokio::test]
async fn keeps_messages_on_disk_until_the_server_is_back() {
    let server = psst_e2e::offline("");
    let relay = server.relay();
    let mut source = server
        .source_at(&relay.address, "laptop", &server.laptop)
        .await;
    let message = Message::new(Level::Info, "made offline");
    let queued = SourceDown::Queued {
        signer: "laptop".into(),
        id: message.id,
    };
    assert_eq!(source.send(&message).await.unwrap(), queued);
    relay.stop();

    let _relay = server.relay();
    server.go_online().await;
    let mut view = server.view().await;
    until_in_history(&mut view, message.id).await;
}

#[tokio::test]
async fn carries_outcomes_and_drops_them_once_the_server_confirms() {
    let server = psst_e2e::start().await;
    let relay = server.relay();
    let mut source = server
        .source_at(&relay.address, "laptop", &server.laptop)
        .await;
    source.subscribe().await.unwrap();
    let mut view = server.view().await;

    let first = question();
    source.send(&first).await.unwrap();
    until_in_history(&mut view, first.id).await;
    let answer = Request::Answer {
        source: "laptop".into(),
        question: first.id,
        choices: vec!["apply".into()],
    };
    assert_eq!(view.request(answer).await.unwrap(), Reply::Done);
    let outcome = source.next_outcome().await.unwrap();
    assert_eq!(
        (outcome.question, outcome.end),
        (
            first.id,
            End::Answered {
                choices: vec!["apply".into()]
            }
        )
    );
    source.confirm(first.id).await.unwrap();

    let second = question();
    source.send(&second).await.unwrap();
    until_in_history(&mut view, second.id).await;
    let dismiss = Request::Dismiss {
        source: "laptop".into(),
        question: second.id,
    };
    assert_eq!(view.request(dismiss).await.unwrap(), Reply::Done);
    assert_eq!(source.next_outcome().await.unwrap().question, second.id);

    let mut local = server
        .source_at(&relay.address, "laptop", &server.laptop)
        .await;
    local.subscribe().await.unwrap();
    assert_eq!(local.next_outcome().await.unwrap().question, second.id);
    let mut direct = server.source().await;
    direct.subscribe().await.unwrap();
    assert_eq!(direct.next_outcome().await.unwrap().question, second.id);
}
