use anyhow::{Context, Result, ensure};
use psst_protocol::{Challenge, End, Event, Level, Message, Reply, Request, Signed};
use uuid::Uuid;

use super::App;
use crate::store::Forgotten;

impl App {
    pub fn log_in(&self, challenge: &Challenge, login: &Signed<Challenge>) -> Result<()> {
        let checked = self
            .views
            .get(&login.signer)
            .context("unknown view")
            .and_then(|key| login.open(key))
            .and_then(|answer| {
                ensure!(&answer == challenge, "answer to another challenge");
                Ok(())
            });
        if let Err(error) = &checked {
            let summary = format!("Refused the view {:?}: {error:#}", login.signer);
            self.record_or_log(Message::new(Level::Warn, summary));
        }
        checked
    }

    pub fn request(&self, request: Request) -> Result<Reply> {
        let mut store = self.store();
        Ok(match request {
            Request::Topics => Reply::Topics {
                topics: store.topics()?,
            },
            Request::Questions => Reply::Messages {
                messages: store.questions()?,
            },
            Request::History {
                source,
                key,
                before,
                limit,
            } => Reply::Messages {
                messages: store.history(&source, key.as_deref(), before, limit)?,
            },
            Request::Search { query, limit } => match store.search(&query, limit) {
                Ok(messages) => Reply::Messages { messages },
                Err(error) => failed(format!("{error:#}")),
            },
            Request::Acknowledge { source, key } => match store.acknowledge(&source, &key)? {
                Some(topic) => {
                    self.publish(Event::Topic(topic));
                    Reply::Done
                }
                None => no_topic(&source, &key),
            },
            Request::Forget { source, key } => match store.forget(&source, &key)? {
                Some(Forgotten { topic, ended }) => {
                    self.publish(Event::Topic(topic));
                    self.publish_ended(ended);
                    Reply::Done
                }
                None => no_topic(&source, &key),
            },
            Request::Answer {
                source,
                question,
                choices,
            } => {
                let Some(form) = store.open_question(&source, question)? else {
                    return Ok(no_question(&source, question));
                };
                if let Err(error) = form.check_answer(&choices) {
                    return Ok(failed(format!("{error:#}")));
                }
                let ended = store.end(&source, question, End::Answered { choices })?;
                self.publish_ended(ended.into_iter().collect());
                Reply::Done
            }
            Request::Dismiss { source, question } => {
                match store.end(&source, question, End::Dismissed)? {
                    Some(ended) => {
                        self.publish_ended(vec![ended]);
                        Reply::Done
                    }
                    None => no_question(&source, question),
                }
            }
        })
    }
}

fn failed(reason: String) -> Reply {
    Reply::Failed { reason }
}

fn no_topic(source: &str, key: &str) -> Reply {
    failed(format!("no topic {key:?} from {source:?}"))
}

fn no_question(source: &str, question: Uuid) -> Reply {
    failed(format!("no open question {question} from {source:?}"))
}
