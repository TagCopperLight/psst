use anyhow::{Context, Result, anyhow, ensure};
use psst_protocol::{Challenge, End, Event, Level, Message, Reply, Request, Signed, Topic};
use uuid::Uuid;

use super::App;
use crate::store::{Filter, Forgotten};

#[derive(Clone, Copy)]
pub struct Acts(bool);

impl App {
    pub fn log_in(&self, challenge: &Challenge, login: &Signed<Challenge>) -> Result<Acts> {
        let checked = match self.views.get(&login.signer) {
            None => Err(anyhow!(
                "Refused the view {:?}, which isn't in its settings",
                login.signer
            )),
            Some(view) => login
                .open(&view.key)
                .and_then(|answer| {
                    ensure!(&answer == challenge, "answer to another challenge");
                    Ok(Acts(view.acts))
                })
                .with_context(|| format!("Refused the view {:?}", login.signer)),
        };
        if let Err(error) = &checked {
            let summary = format!("{error:#}");
            let mut message = Message::new(Level::Warn, summary);
            message.key = Some("views".into());
            self.record_or_log(message);
        }
        checked
    }

    pub fn request(&self, request: Request, acts: Acts) -> Result<Reply> {
        if request.acts() && !acts.0 {
            return Ok(failed("this view only reads".into()));
        }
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
                level,
                text,
                before,
                limit,
            } => {
                let filter = Filter {
                    source: source.as_deref(),
                    key: key.as_deref(),
                    level,
                    text: text.as_deref(),
                    before,
                    limit,
                };
                match store.history(filter) {
                    Ok(messages) => Reply::Messages { messages },
                    Err(error) => failed(format!("{error:#}")),
                }
            }
            Request::Activity { since, until, bins } => match store.activity(since, until, bins) {
                Ok(topics) => Reply::Activity { topics },
                Err(error) => failed(format!("{error:#}")),
            },
            Request::Received { after, limit } => Reply::Messages {
                messages: store.received(after, limit)?,
            },
            Request::Acknowledge { source, key } => {
                match store.acknowledge(&source, &key, true)? {
                    Some(topic) => self.changed(topic),
                    None => no_topic(&source, &key),
                }
            }
            Request::Unacknowledge { source, key } => {
                match store.acknowledge(&source, &key, false)? {
                    Some(topic) => self.changed(topic),
                    None => no_topic(&source, &key),
                }
            }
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

    fn changed(&self, topic: Topic) -> Reply {
        self.publish(Event::Topic(topic));
        Reply::Done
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
