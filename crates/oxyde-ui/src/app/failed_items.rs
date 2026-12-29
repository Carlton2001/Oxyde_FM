//! The items of running operations that failed: each waits for the user, who tries it
//! again, goes on without it or stops the operation. One is shown at a time.
use super::*;
use oxyde_fs::systems::file_ops::{FailedItem, FailedStep, FailureAnswer};

pub(crate) struct FailedItemPrompt {
    operation: String,
    pub(crate) item: FailedItem,
    /// The main window the operation was asked in.
    pub(super) window: Option<WindowId>,
    pub(crate) cancel: FocusHandle,
    pub(crate) skip_all: FocusHandle,
    pub(crate) skip: FocusHandle,
    pub(crate) anyway: FocusHandle,
    pub(crate) retry: FocusHandle,
    pub(crate) administrator: FocusHandle,
}

impl FailedItemPrompt {
    /// The main button.
    pub(super) fn default_focus(&self) -> &FocusHandle {
        let item = &self.item;
        // Enter never deletes for good.
        if item.step == FailedStep::Deletion {
            return &self.cancel;
        }
        match (item.administrator, item.retry, item.others) {
            (true, ..) => &self.administrator,
            (_, true, _) => &self.retry,
            (_, false, true) => &self.skip,
            (_, false, false) => &self.cancel,
        }
    }
}

impl OxydeApp {
    /// Follows what `operation` asks: its question is queued, and goes once it is answered
    /// or the operation has ended.
    pub(super) fn follow_failed_item(
        &mut self,
        operation: &str,
        asking: bool,
        cx: &mut Context<Self>,
    ) {
        let known = self
            .failed_items
            .iter()
            .position(|prompt| prompt.operation == operation);
        if !asking && known.is_none() {
            return;
        }
        let item = asking
            .then(|| self.file_ops.failed_item(operation))
            .flatten();
        if let Some(known) = known {
            let question = Some(self.failed_items[known].item.question);
            if item.as_ref().map(|item| item.question) == question {
                return;
            }
            self.failed_items.remove(known);
        }
        if let Some(item) = item {
            self.failed_items.push_back(FailedItemPrompt {
                operation: operation.into(),
                item,
                window: self.operation_windows.get(operation).copied().flatten(),
                cancel: cx.focus_handle(),
                skip_all: cx.focus_handle(),
                skip: cx.focus_handle(),
                anyway: cx.focus_handle(),
                retry: cx.focus_handle(),
                administrator: cx.focus_handle(),
            });
        }
        cx.notify();
    }

    /// Answers the question shown; None cancels its operation.
    pub(crate) fn answer_failed_item(
        &mut self,
        answer: Option<FailureAnswer>,
        cx: &mut Context<Self>,
    ) {
        let Some(prompt) = self.failed_items.pop_front() else {
            return;
        };
        match answer {
            Some(answer) => {
                self.file_ops
                    .answer_failure(&prompt.operation, prompt.item.question, answer);
            }
            None => {
                self.file_ops.cancel_operation(&prompt.operation);
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
#[path = "failed_items/tests/focus.rs"]
mod tests;
