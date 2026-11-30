use anyhow::{Result, ensure};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Signable;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub items: Vec<Item>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<Timestamp>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub label: String,
    pub choices: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    pub source: String,
    pub question: Uuid,
    pub time: Timestamp,
    pub end: End,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum End {
    Answered { choices: Vec<String> },
    Replaced { by: Uuid },
    Expired,
    Dismissed,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub question: Uuid,
}

impl Signable for Outcome {
    const NAMESPACE: &'static str = "psst-outcome";
}

impl Signable for Confirmation {
    const NAMESPACE: &'static str = "psst-confirmation";
}

impl Form {
    pub fn check(&self) -> Result<()> {
        ensure!(!self.items.is_empty(), "the form has no items");
        for item in &self.items {
            ensure!(!item.label.trim().is_empty(), "an item has no label");
            ensure!(
                !item.choices.is_empty(),
                "the item {:?} has no choices",
                item.label
            );
        }
        Ok(())
    }

    pub fn check_answer(&self, choices: &[String]) -> Result<()> {
        ensure!(
            choices.len() == self.items.len(),
            "the answer has {} choices for {} items",
            choices.len(),
            self.items.len()
        );
        for (item, choice) in self.items.iter().zip(choices) {
            ensure!(
                item.choices.contains(choice),
                "{choice:?} isn't a choice for {:?}",
                item.label
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> Form {
        let item = |label: &str| Item {
            label: label.into(),
            choices: vec!["yes".into(), "no".into()],
        };
        Form {
            items: vec![item("apply"), item("reboot")],
            expires: None,
        }
    }

    #[test]
    fn an_answer_takes_one_listed_choice_per_item() {
        let answer = |choices: &[&str]| {
            form().check_answer(&choices.iter().map(|c| c.to_string()).collect::<Vec<_>>())
        };
        assert!(answer(&["yes", "no"]).is_ok());
        assert!(answer(&["yes"]).is_err());
        assert!(answer(&["yes", "maybe"]).is_err());
    }
}
