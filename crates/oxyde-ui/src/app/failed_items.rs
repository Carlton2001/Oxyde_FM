//! The items of running operations that failed: each waits for the user, who tries it
//! again, goes on without it or stops the operation. One is shown at a time.
use super::*;
use oxyde_fs::systems::file_ops::{FailedItem, FailedStep, FailureAnswer};
use std::time::Duration;

pub(crate) struct FailedItemPrompt {
    pub(crate) operation: String,
    pub(crate) item: FailedItem,
    /// The main window the operation was asked in.
    pub(super) window: Option<WindowId>,
    /// The user asked for it last, rather than it opening by itself.
    pub(super) brought_back: bool,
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

    /// What closing the question answers: a deletion has already removed the rest, only these
    /// items are kept. None cancels the operation.
    pub(crate) fn closed(&self) -> Option<FailureAnswer> {
        self.deletes().then_some(FailureAnswer::Skip)
    }

    pub(crate) fn deletes(&self) -> bool {
        matches!(self.item.step, FailedStep::Deletion | FailedStep::Recycling)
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
                brought_back: false,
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

    /// Answers `question` of `operation`, as it was shown: another one may have taken its
    /// place since. None cancels the operation.
    pub(crate) fn answer_failed_item(
        &mut self,
        operation: &str,
        question: u64,
        answer: Option<FailureAnswer>,
        cx: &mut Context<Self>,
    ) {
        let asked = self
            .failed_items
            .iter()
            .position(|prompt| prompt.operation == operation && prompt.item.question == question);
        let Some(prompt) = asked.and_then(|asked| self.failed_items.remove(asked)) else {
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

    /// Puts what `operation` asks before the questions of the others; false when it asks
    /// nothing.
    fn put_question_first(&mut self, operation: &str, cx: &mut Context<Self>) -> bool {
        let asked = self
            .failed_items
            .iter()
            .position(|prompt| prompt.operation == operation);
        let Some(mut prompt) = asked.and_then(|asked| self.failed_items.remove(asked)) else {
            return false;
        };
        for other in &mut self.failed_items {
            other.brought_back = false;
        }
        prompt.brought_back = true;
        self.failed_items.push_front(prompt);
        cx.notify();
        true
    }

    /// The operations window shows the question over itself when Oxyde has no browsing window
    /// left to ask in, a file chooser having closed.
    pub(crate) fn ask_over_operations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.question_without_window() {
            self.ensure_dialog_window(dialog_windows::DialogKind::FailedItem, window, cx);
        }
    }

    fn question_without_window(&self) -> bool {
        self.failed_items
            .front()
            .is_some_and(|prompt| self.report_window(prompt.window).is_none())
    }
}

/// Brings the question of `operation` in front, over its main window, which comes back from
/// the taskbar if need be. Not shown yet, it opens as that window is drawn.
pub(crate) fn show_question(app: &Entity<OxydeApp>, operation: &str, cx: &mut App) {
    let (app, operation) = (app.clone(), operation.to_owned());
    // The windows are free once the event that asks for it has ended.
    cx.defer(move |cx| {
        let asking = app.update(cx, |app, cx| {
            // Asked, or answered, since the last time the operation was looked at.
            app.follow_failed_item(&operation, true, cx);
            app.put_question_first(&operation, cx)
        });
        if !asking {
            return;
        }
        let state = app.read(cx);
        let shown = dialog_windows::failed_item_window(state, cx);
        let over = match shown {
            Some((_, over)) => Some(over),
            None => {
                let first = state.failed_items.front();
                first.and_then(|prompt| state.report_window(prompt.window))
            }
        };
        let hidden = over.filter(|over| {
            over.update(cx, |_, window, _| {
                let hidden = !window.visibility().is_visible();
                if hidden || shown.is_none() {
                    window.activate_window();
                }
                hidden
            })
            .unwrap_or(false)
        });
        let Some((question, _)) = shown else { return };
        let _ = question.update(cx, |_, window, _| window.activate_window());
        if let Some(over) = hidden {
            keep_question_active(question, over, cx);
        }
    });
}

/// A window coming back from the taskbar takes the keyboard after its question was given it:
/// the question takes it again once that window is there.
fn keep_question_active(question: AnyWindowHandle, over: AnyWindowHandle, cx: &mut App) {
    cx.spawn(async move |cx| {
        for _ in 0..20 {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let back = over.update(cx, |_, window, _| window.visibility().is_visible());
            if back.unwrap_or(true) {
                let _ = question.update(cx, |_, window, _| {
                    if !window.is_window_active() {
                        window.activate_window();
                    }
                });
                break;
            }
        }
    })
    .detach();
}

#[cfg(test)]
#[path = "failed_items/tests/focus.rs"]
mod tests;

#[cfg(test)]
#[path = "failed_items/tests/queue.rs"]
mod queue_tests;
