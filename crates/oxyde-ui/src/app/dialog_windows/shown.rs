//! The question a prompt's window shows, and the keys that must not answer it.
use super::DialogKind;
use crate::app::OxydeApp;
use gpui::Context;
use std::time::{Duration, Instant};

/// A question that opens by itself takes the keyboard from whatever the user was typing in:
/// it hears nothing until no key has come for this long.
const TYPING_ENDS: Duration = Duration::from_millis(500);

/// A question, told from the others that wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Question {
    /// Empty for conflicts, asked before their operation exists.
    pub(in crate::app) operation: String,
    pub(in crate::app) number: u64,
}

#[derive(Default)]
pub(super) struct Shown {
    question: Option<Question>,
    /// As last drawn: whether it opened by itself.
    by_itself: bool,
    /// When it opened by itself or was given the keyboard, or the last key it ignored since.
    ignoring_since: Option<Instant>,
}

impl DialogKind {
    /// The question asked first, and whether it opens by itself rather than right after the
    /// user asked for it. None for the prompts one asks for.
    pub(in crate::app) fn question(self, app: &OxydeApp) -> Option<(Question, bool)> {
        match self {
            Self::FailedItem => app.failed_items.front().map(|prompt| {
                let question = Question {
                    operation: prompt.operation.clone(),
                    number: prompt.item.question,
                };
                (question, !prompt.brought_back)
            }),
            Self::Conflict => app.pending_file_operations.front().map(|pending| {
                let question = Question {
                    operation: String::new(),
                    number: pending.id,
                };
                (question, pending.opens_by_itself)
            }),
            _ => None,
        }
    }
}

impl OxydeApp {
    /// The window showing `question` was closed: its operation stops, or goes on as its close
    /// button says. Another question may have come first since, and this one may have ended.
    pub(in crate::app) fn cancel_question(&mut self, question: &Question, cx: &mut Context<Self>) {
        let Question { operation, number } = question;
        if !operation.is_empty() {
            let asked = self
                .failed_items
                .iter()
                .find(|prompt| prompt.operation == *operation && prompt.item.question == *number);
            if let Some(answer) = asked.map(|prompt| prompt.closed()) {
                self.answer_failed_item(operation, *number, answer, cx);
            }
            return;
        }
        let first = self.pending_file_operations.front();
        if first.is_some_and(|pending| pending.id == *number) {
            self.cancel_pending_file_operation(cx);
        }
    }
}

impl Shown {
    /// `question` is drawn, with whether it opened by itself.
    pub(super) fn show(&mut self, question: Option<(Question, bool)>, now: Instant) {
        let (question, by_itself) = question.unzip();
        let by_itself = by_itself.unwrap_or(false);
        if self.question != question {
            self.question = question;
            self.ignoring_since = by_itself.then_some(now);
        } else if self.by_itself && !by_itself {
            // The user has just brought it back.
            self.ignoring_since = None;
        }
        self.by_itself = by_itself;
    }

    /// It is given a keyboard it did not have: as if it opened by itself.
    pub(super) fn takes_keyboard(&mut self, now: Instant) {
        self.ignoring_since = Some(now);
    }

    pub(super) fn question(&self) -> Option<&Question> {
        self.question.as_ref()
    }

    /// The user may still be typing for something else.
    pub(super) fn ignores_keys(&self, now: Instant) -> bool {
        self.ignoring_since
            .is_some_and(|since| now.saturating_duration_since(since) < TYPING_ENDS)
    }

    /// Whether the prompt must not hear `key`: typed for something else, or an Enter or Escape
    /// held since a question before it. Tab and the arrows answer nothing.
    pub(super) fn ignores(&mut self, key: &str, held: bool, now: Instant) -> bool {
        if matches!(key, "tab" | "up" | "down" | "left" | "right") {
            return false;
        }
        if self.ignores_keys(now) {
            self.ignoring_since = Some(now);
            return true;
        }
        held && matches!(key, "enter" | "escape")
    }
}

#[cfg(test)]
#[path = "shown/tests/keys.rs"]
mod keys_tests;

#[cfg(test)]
#[path = "shown/tests/conflicts.rs"]
mod conflicts_tests;
