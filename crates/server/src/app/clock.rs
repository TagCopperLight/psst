use anyhow::Result;
use jiff::Timestamp;
use psst_protocol::Event;
use tokio::time::sleep;

use super::App;

impl App {
    pub async fn watch_clock(&self) -> Result<()> {
        loop {
            let changed = self.clock_changed.notified();
            let Some(next) = self.store().next_wake()? else {
                changed.await;
                continue;
            };
            let wait = std::time::Duration::try_from(next.duration_since(Timestamp::now()))
                .unwrap_or_default();
            tokio::select! {
                () = sleep(wait) => self.tick(Timestamp::now())?,
                () = changed => {}
            }
        }
    }

    fn tick(&self, now: Timestamp) -> Result<()> {
        let mut store = self.store();
        for (record, topic) in store.mark_overdue(now)? {
            self.publish(Event::Message(record));
            self.publish(Event::Topic(topic));
        }
        self.publish_ended(store.expire(now)?);
        Ok(())
    }
}
