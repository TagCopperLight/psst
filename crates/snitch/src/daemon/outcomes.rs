use std::sync::Arc;

use psst_protocol::Outcome;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::Daemon;
use crate::upstream::Up;

impl Daemon {
    pub(super) fn dispatch(self: Arc<Self>, outcome: Outcome) {
        if !self.handling().insert(outcome.question) {
            return;
        }
        let waiter = self.waiters().remove(&outcome.question);
        let outcome = match waiter {
            Some(waiter) => match waiter.send(outcome) {
                Ok(()) => return,
                Err(outcome) => outcome,
            },
            None => outcome,
        };
        tokio::spawn(async move { self.handle(outcome).await });
    }

    pub(super) async fn handle(&self, outcome: Outcome) {
        let script = match self.state().question_script(outcome.question) {
            Ok(script) => script.and_then(|name| self.scripts.get(&name).cloned()),
            Err(error) => {
                eprintln!("snitch: {error:#}");
                None
            }
        };
        if let Some(script) = script
            && let Some(answer) = &script.answer
        {
            match serde_json::to_vec(&outcome) {
                Ok(input) => self.run_script(&script, answer, Some(input)).await,
                Err(error) => eprintln!("snitch: {error:#}"),
            }
        }
        self.finish(outcome.question).await;
    }

    pub(super) async fn finish(&self, question: Uuid) {
        let confirmed = async {
            let (reply, receive) = oneshot::channel();
            self.up.send(Up::Confirm(question, reply)).await?;
            receive.await??;
            self.state().drop_question(question)
        }
        .await;
        if let Err(error) = confirmed {
            eprintln!("snitch: could not confirm {question}: {error:#}");
        }
        self.handling().remove(&question);
    }
}
