use std::sync::Arc;

use ksni::{
    Icon, MenuItem, ToolTip, Tray,
    menu::{CheckmarkItem, StandardItem},
};
use tokio::sync::mpsc;

use crate::icon::{AppIcon, Badge};

#[derive(Clone, Debug)]
pub enum TrayCommand {
    OpenHome,
    ToggleMute,
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub connected: bool,
    pub questions: usize,
    pub errors: usize,
    pub warnings: usize,
    pub muted: bool,
}

impl Summary {
    pub fn badge(&self) -> Badge {
        if !self.connected {
            Badge::Disconnected
        } else if self.questions > 0 {
            Badge::Question
        } else if self.errors > 0 {
            Badge::Error
        } else if self.warnings > 0 {
            Badge::Warn
        } else {
            Badge::None
        }
    }

    pub fn description(&self) -> String {
        if !self.connected {
            return "Disconnected".into();
        }
        let mut parts = Vec::new();
        if self.questions > 0 {
            parts.push(count(self.questions, "question"));
        }
        if self.errors > 0 {
            parts.push(count(self.errors, "error"));
        }
        if self.warnings > 0 {
            parts.push(count(self.warnings, "warning"));
        }
        let base = if parts.is_empty() {
            "All clear".into()
        } else {
            parts.join(", ")
        };
        if self.muted {
            format!("{base} (muted)")
        } else {
            base
        }
    }
}

fn count(n: usize, singular: &str) -> String {
    if n == 1 {
        format!("1 {singular}")
    } else {
        format!("{n} {singular}s")
    }
}

pub struct PsstTray {
    icon: Arc<AppIcon>,
    has_web: bool,
    commands: mpsc::UnboundedSender<TrayCommand>,
    pub summary: Summary,
}

impl PsstTray {
    pub fn new(
        icon: Arc<AppIcon>,
        has_web: bool,
        commands: mpsc::UnboundedSender<TrayCommand>,
    ) -> Self {
        Self {
            icon,
            has_web,
            commands,
            summary: Summary::default(),
        }
    }
}

impl Tray for PsstTray {
    fn id(&self) -> String {
        "psst".into()
    }

    fn title(&self) -> String {
        format!("psst · {}", self.summary.description())
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![self.icon.tray(self.summary.badge())]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "psst".into(),
            description: self.summary.description(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if self.has_web {
            let _ = self.commands.send(TrayCommand::OpenHome);
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = vec![
            StandardItem {
                label: self.summary.description(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
        ];
        if self.has_web {
            items.push(
                StandardItem {
                    label: "Open psst".into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.commands.send(TrayCommand::OpenHome);
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(
            CheckmarkItem {
                label: "Mute notifications".into(),
                checked: self.summary.muted,
                activate: Box::new(|this: &mut Self| {
                    let _ = this.commands.send(TrayCommand::ToggleMute);
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.commands.send(TrayCommand::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_badge_and_description_follow_priority() {
        let mut summary = Summary::default();
        assert_eq!(summary.badge(), Badge::Disconnected);
        assert_eq!(summary.description(), "Disconnected");

        summary.connected = true;
        assert_eq!(summary.badge(), Badge::None);
        assert_eq!(summary.description(), "All clear");

        summary.warnings = 2;
        assert_eq!(summary.badge(), Badge::Warn);
        assert_eq!(summary.description(), "2 warnings");

        summary.errors = 1;
        assert_eq!(summary.badge(), Badge::Error);
        assert_eq!(summary.description(), "1 error, 2 warnings");

        summary.questions = 1;
        summary.muted = true;
        assert_eq!(summary.badge(), Badge::Question);
        assert_eq!(
            summary.description(),
            "1 question, 1 error, 2 warnings (muted)"
        );
    }
}
