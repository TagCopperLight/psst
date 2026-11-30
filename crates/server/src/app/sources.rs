use anyhow::{Context, Result};
use psst_protocol::{Confirmation, Event, Message, Outcome, Signed, SourceDown};

use super::App;
use crate::store::Added;

impl App {
    pub fn receive(&self, signed: Signed<Message>) -> Result<SourceDown> {
        let id = signed
            .peek_uuid("id")
            .inspect_err(|error| self.record_drop(&signed.signer, &format!("{error:#}")))?;
        let message = match self.verify(&signed) {
            Ok(message) => message,
            Err(reason) => {
                self.record_drop(&signed.signer, &format!("message {id}: {reason}"));
                return Ok(SourceDown::Refused {
                    signer: signed.signer,
                    id,
                    reason,
                });
            }
        };
        let added = self.store().add(&signed.signer, &message, &signed)?;
        if let Some(Added {
            record,
            topic,
            ended,
        }) = added
        {
            self.publish(Event::Message(record));
            if let Some(topic) = topic {
                self.publish(Event::Topic(topic));
            }
            self.publish_ended(ended);
            if message.due.is_some() || message.form.as_ref().is_some_and(|f| f.expires.is_some()) {
                self.clock_changed.notify_one();
            }
        }
        Ok(SourceDown::Received {
            signer: signed.signer,
            id,
        })
    }

    fn verify(&self, signed: &Signed<Message>) -> Result<Message, String> {
        let key = self.sources.get(&signed.signer).ok_or("unknown source")?;
        let message = signed.open(key).map_err(|error| format!("{error:#}"))?;
        message.check().map_err(|error| format!("{error:#}"))?;
        Ok(message)
    }

    pub fn confirm(&self, signed: Signed<Confirmation>) -> Result<SourceDown> {
        let question = signed.peek_uuid("question")?;
        let confirmed = self
            .sources
            .get(&signed.signer)
            .context("unknown source")
            .and_then(|key| signed.open(key));
        let reply = match confirmed {
            Ok(confirmation) => {
                self.store()
                    .confirm(&signed.signer, confirmation.question)?;
                SourceDown::Confirmed {
                    signer: signed.signer,
                    question,
                }
            }
            Err(error) => SourceDown::Unconfirmed {
                signer: signed.signer,
                question,
                reason: format!("{error:#}"),
            },
        };
        Ok(reply)
    }

    pub fn unconfirmed(&self, source: &str) -> Result<Vec<Signed<Outcome>>> {
        self.store().unconfirmed(source)
    }
}
