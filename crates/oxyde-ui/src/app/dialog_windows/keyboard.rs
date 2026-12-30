//! Which window has the keyboard once a prompt closes. The system gives it to the main
//! window the prompt was over, even when a question waiting there had it before.
use super::{DialogKind, DialogWindow};
use gpui::*;

/// A prompt open over a main window.
struct Waiting {
    question: AnyWindowHandle,
    over: WindowId,
    /// Not a question left usable next to its main window: one that locks it.
    locks: bool,
}

fn waiting(cx: &mut App) -> Vec<Waiting> {
    let windows = cx.windows().into_iter();
    windows
        .filter_map(|handle| {
            let dialog = handle.downcast::<DialogWindow>()?;
            let shown = dialog.update(cx, |view, window, _| {
                let locks = view.kind.locks_owner();
                let asks = view.shown.question().is_some() && window.visibility().is_visible();
                (locks || asks).then(|| (view.owner_window.window_id(), locks))
            });
            let (over, locks) = shown.ok()??;
            Some(Waiting {
                question: handle,
                over,
                locks,
            })
        })
        .collect()
}

impl DialogKind {
    /// Opens on its own, whatever the user was doing in the main window.
    fn comes_unasked(self) -> bool {
        matches!(self, Self::Notice | Self::Administrator)
    }
}

/// The question that takes the keyboard after a prompt over `owner`; `before` had it when
/// the prompt opened. None leaves it to the main window, where the user opened the prompt, or
/// to the prompt that replaced it, such as the name asked again.
fn next(
    kind: DialogKind,
    waiting: &[Waiting],
    owner: WindowId,
    before: Option<AnyWindowHandle>,
) -> Option<AnyWindowHandle> {
    let from_main = before.is_some_and(|before| before.window_id() == owner);
    if from_main && !kind.comes_unasked() {
        return None;
    }
    let mut over = waiting.iter().filter(|waiting| waiting.over == owner);
    if over.clone().any(|waiting| waiting.locks) {
        return None;
    }
    let first = over.clone().next();
    over.find(|waiting| Some(waiting.question) == before)
        .or(first)
        .map(|waiting| waiting.question)
}

/// A prompt over `owner` has closed while it had the keyboard.
pub(super) fn give_back(
    kind: DialogKind,
    owner: WindowId,
    before: Option<AnyWindowHandle>,
    cx: &mut App,
) {
    if let Some(question) = next(kind, &waiting(cx), owner, before) {
        let Some(question) = question.downcast::<DialogWindow>() else {
            return;
        };
        let _ = question.update(cx, |view, window, _| {
            // The user may be answering the notice, or typing for the main window.
            if before != Some(question.into()) {
                view.shown.takes_keyboard(std::time::Instant::now());
            }
            window.activate_window();
        });
    }
}

#[cfg(test)]
#[path = "keyboard/tests/next.rs"]
mod tests;
