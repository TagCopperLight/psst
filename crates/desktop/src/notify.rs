use std::{collections::HashMap, sync::Arc};

use anyhow::Result;
use futures_util::StreamExt;
use tokio::sync::{Mutex, mpsc};
use zbus::{
    Connection, proxy,
    zvariant::{Structure, Value},
};

use crate::icon::AppIcon;

#[derive(Clone, Debug)]
pub enum Action {
    Open(String),
    Acknowledge { source: String, key: String },
}

#[derive(Clone, Debug)]
pub struct Alert {
    pub tag: String,
    pub title: String,
    pub body: String,
    pub urgency: u8,
    pub url: Option<String>,
    pub ack: Option<(String, String)>,
}

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    fn close_notification(&self, id: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action_key: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;
}

struct Active {
    tag: String,
    url: Option<String>,
    ack: Option<(String, String)>,
}

#[derive(Default)]
struct Tracked {
    by_tag: HashMap<String, u32>,
    by_id: HashMap<u32, Active>,
}

pub struct Notifier {
    proxy: NotificationsProxy<'static>,
    icon: Arc<AppIcon>,
    tracked: Arc<Mutex<Tracked>>,
}

impl Notifier {
    pub async fn connect(
        icon: Arc<AppIcon>,
        actions: mpsc::UnboundedSender<Action>,
    ) -> Result<Self> {
        let connection = Connection::session().await?;
        let proxy = NotificationsProxy::new(&connection).await?;
        let tracked = Arc::new(Mutex::new(Tracked::default()));
        spawn_signals(proxy.clone(), tracked.clone(), actions);
        Ok(Self {
            proxy,
            icon,
            tracked,
        })
    }

    pub async fn show(&self, alert: Alert) -> Result<()> {
        let replaces = self
            .tracked
            .lock()
            .await
            .by_tag
            .get(&alert.tag)
            .copied()
            .unwrap_or(0);
        let mut buttons = Vec::new();
        if alert.url.is_some() {
            buttons.push("default");
            buttons.push("Open");
        }
        if alert.ack.is_some() {
            buttons.push("ack");
            buttons.push("Acknowledge");
        }
        let image = Structure::from((
            self.icon.width,
            self.icon.height,
            self.icon.width * 4,
            true,
            8i32,
            4i32,
            self.icon.rgba.as_slice(),
        ));
        let mut hints = HashMap::new();
        hints.insert("urgency", Value::U8(alert.urgency));
        hints.insert("image-data", Value::Structure(image));
        hints.insert("desktop-entry", Value::from("psst-desktop"));

        let id = self
            .proxy
            .notify(
                "psst",
                replaces,
                "",
                &alert.title,
                &alert.body,
                &buttons,
                hints,
                -1,
            )
            .await?;

        let mut tracked = self.tracked.lock().await;
        if let Some(old) = tracked.by_tag.insert(alert.tag.clone(), id)
            && old != id
        {
            tracked.by_id.remove(&old);
        }
        tracked.by_id.insert(
            id,
            Active {
                tag: alert.tag,
                url: alert.url,
                ack: alert.ack,
            },
        );
        Ok(())
    }

    pub async fn close(&self, tag: &str) -> Result<()> {
        let id = {
            let mut tracked = self.tracked.lock().await;
            let Some(id) = tracked.by_tag.remove(tag) else {
                return Ok(());
            };
            tracked.by_id.remove(&id);
            id
        };
        self.proxy.close_notification(id).await?;
        Ok(())
    }
}

fn spawn_signals(
    proxy: NotificationsProxy<'static>,
    tracked: Arc<Mutex<Tracked>>,
    actions: mpsc::UnboundedSender<Action>,
) {
    tokio::spawn(async move {
        let Ok(mut invoked) = proxy.receive_action_invoked().await else {
            return;
        };
        let Ok(mut closed) = proxy.receive_notification_closed().await else {
            return;
        };
        loop {
            tokio::select! {
                Some(signal) = invoked.next() => {
                    let Ok(args) = signal.args() else { continue };
                    let item = tracked.lock().await.by_id.get(&args.id).map(|active| (active.url.clone(), active.ack.clone()));
                    let Some((url, ack)) = item else { continue };
                    match args.action_key.as_str() {
                        "default" => {
                            if let Some(url) = url {
                                let _ = actions.send(Action::Open(url));
                            }
                        }
                        "ack" => {
                            if let Some((source, key)) = ack {
                                let _ = actions.send(Action::Acknowledge { source, key });
                            }
                        }
                        _ => {}
                    }
                }
                Some(signal) = closed.next() => {
                    let Ok(args) = signal.args() else { continue };
                    let mut guard = tracked.lock().await;
                    if let Some(active) = guard.by_id.remove(&args.id)
                        && guard.by_tag.get(&active.tag) == Some(&args.id)
                    {
                        guard.by_tag.remove(&active.tag);
                    }
                }
                else => break,
            }
        }
    });
}
