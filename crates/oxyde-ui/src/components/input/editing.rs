//! Editing by words and taking edits back, as native fields do: Ctrl with the arrows
//! moves by words (to a word's end under GTK, to the next word's start under Windows),
//! with Shift extends the selection, with Backspace or Delete erases a word; Ctrl+Z
//! undoes and Ctrl+Shift+Z or Ctrl+Y redoes, typing grouped by words. Password
//! fields keep no history and take their text as one word.
use super::TextInput;
use gpui::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

actions!(
    input,
    [
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        DeleteWordLeft,
        DeleteWordRight,
        Undo,
        Redo
    ]
);

pub(super) fn bindings() -> [KeyBinding; 9] {
    [
        KeyBinding::new("ctrl-left", WordLeft, Some("TextInput")),
        KeyBinding::new("ctrl-right", WordRight, Some("TextInput")),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, Some("TextInput")),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, Some("TextInput")),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, Some("TextInput")),
        KeyBinding::new("ctrl-delete", DeleteWordRight, Some("TextInput")),
        KeyBinding::new("ctrl-z", Undo, Some("TextInput")),
        KeyBinding::new("ctrl-shift-z", Redo, Some("TextInput")),
        KeyBinding::new("ctrl-y", Redo, Some("TextInput")),
    ]
}

/// Steps kept to undo: enough for a field's edits, bounded for a long session.
const HISTORY_LIMIT: usize = 100;

/// A text and its selection, as an undo restores them.
struct Snapshot {
    content: String,
    selection: Range<usize>,
}

/// The field's edits to undo and redo.
#[derive(Default)]
pub(super) struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Where typing goes on, so the next letter joins the same step.
    typing_at: Option<usize>,
}

impl History {
    fn push(&mut self, content: &str, selection: Range<usize>) {
        if self.undo.len() == HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(Snapshot {
            content: content.to_owned(),
            selection,
        });
    }

    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }
}

/// Whether a grapheme belongs to a word: letters and digits. Spaces, dots, dashes and
/// other punctuation part words, so a file's extension is a word of its own.
fn is_word(grapheme: &str) -> bool {
    grapheme.chars().next().is_some_and(char::is_alphanumeric)
}

/// Where Ctrl+Left goes: the start of the word before `index`, or within which it is.
pub(super) fn previous_word_start(text: &str, index: usize) -> usize {
    let mut graphemes = text[..index].grapheme_indices(true).rev().peekable();
    while graphemes.next_if(|(_, g)| !is_word(g)).is_some() {}
    let mut start = graphemes.peek().map_or(0, |(i, g)| i + g.len());
    while let Some((i, _)) = graphemes.next_if(|(_, g)| is_word(g)) {
        start = i;
    }
    start
}

/// Where Ctrl+Right goes: the end of the word after `index` under GTK, the start of
/// the next word under Windows.
pub(super) fn next_word(text: &str, index: usize) -> usize {
    let mut graphemes = text[index..].grapheme_indices(true).peekable();
    let windows = cfg!(target_os = "windows");
    while graphemes.next_if(|(_, g)| is_word(g) == windows).is_some() {}
    while graphemes.next_if(|(_, g)| is_word(g) != windows).is_some() {}
    graphemes.peek().map_or(text.len(), |(i, _)| index + i)
}

impl TextInput {
    /// Before an edit of the field (erasing, pasting) replaces `range` with `text`: keeps
    /// the text to come back to.
    pub(super) fn remember_edit(&mut self, range: &Range<usize>, text: &str) {
        self.remember(range, text, false);
    }

    /// The same before the input method types `text`, which keeps nothing more when it
    /// goes on with the same word.
    pub(super) fn remember_typing(&mut self, range: &Range<usize>, text: &str) {
        self.remember(range, text, true);
    }

    fn remember(&mut self, range: &Range<usize>, text: &str, typed: bool) {
        if self.password || self.marked_range.is_some() {
            return;
        }
        let word = typed && !text.is_empty() && !text.contains(char::is_whitespace);
        if !(word && range.is_empty() && self.history.typing_at == Some(range.start)) {
            self.history
                .push(&self.content, self.selected_range.clone());
        }
        self.history.typing_at = word.then_some(range.start + text.len());
        self.history.redo.clear();
    }

    /// Before a composition starts: the step to come back to is the text before it.
    /// Only its commit says where the word ends.
    pub(super) fn begin_composition(&mut self, range: &Range<usize>, text: &str) {
        self.remember_typing(range, text);
        self.history.typing_at = None;
    }

    /// Once a composition is over: one cancelled leaves no step to undo, and what is
    /// typed at `word_end` goes on with the word composed.
    pub(super) fn end_composition(&mut self, word_end: Option<usize>) {
        let undo = &mut self.history.undo;
        let cancelled = undo.last().is_some_and(|step| step.content == self.content);
        if cancelled {
            undo.pop();
        }
        self.history.typing_at = word_end.filter(|_| !cancelled);
    }

    /// Before the whole text changes (a completion taken, the field emptied).
    pub(super) fn remember_text(&mut self) {
        let all = 0..self.content.len();
        self.remember_edit(&all, "");
    }

    fn word_left_of(&self, index: usize) -> usize {
        if self.password {
            0
        } else {
            previous_word_start(&self.content, index)
        }
    }

    fn word_right_of(&self, index: usize) -> usize {
        if self.password {
            self.content.len()
        } else {
            next_word(&self.content, index)
        }
    }

    fn place_caret(&mut self, caret: usize, cx: &mut Context<Self>) {
        self.selected_range = caret..caret;
        self.selection_anchor = caret;
        self.selection_reversed = false;
        self.reset_blinking(cx);
    }

    pub(super) fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let caret = self.word_left_of(self.caret());
        self.place_caret(caret, cx);
    }

    pub(super) fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        let caret = self.word_right_of(self.caret());
        self.place_caret(caret, cx);
    }

    pub(super) fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = self.word_left_of(self.caret());
        self.extend_to(caret, cx);
    }

    pub(super) fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = self.word_right_of(self.caret());
        self.extend_to(caret, cx);
    }

    /// Erases the selection, else from the caret to `end`.
    fn erase_to(&mut self, end: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let caret = self.selected_range.start;
            if end == caret {
                self.reset_blinking(cx);
                return;
            }
            self.selected_range = caret.min(end)..caret.max(end);
        }
        self.replace_selection("", window, cx);
    }

    pub(super) fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let end = self.word_left_of(self.selected_range.start);
        self.erase_to(end, window, cx);
    }

    pub(super) fn delete_word_right(
        &mut self,
        _: &DeleteWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let end = self.word_right_of(self.selected_range.end);
        self.erase_to(end, window, cx);
    }

    pub(super) fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.history.undo.pop() {
            let current = self.take_snapshot(snapshot);
            self.history.redo.push(current);
            self.after_history(window, cx);
        }
    }

    pub(super) fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.history.redo.pop() {
            let current = self.take_snapshot(snapshot);
            self.history.undo.push(current);
            self.after_history(window, cx);
        }
    }

    /// Puts `snapshot` in the field and returns what it replaced.
    fn take_snapshot(&mut self, snapshot: Snapshot) -> Snapshot {
        let current = Snapshot {
            content: std::mem::replace(&mut self.content, snapshot.content),
            selection: self.selected_range.clone(),
        };
        let end = self.content.len();
        self.selected_range = snapshot.selection.start.min(end)..snapshot.selection.end.min(end);
        self.selection_anchor = self.selected_range.start;
        self.selection_reversed = false;
        self.marked_range = None;
        self.history.typing_at = None;
        current
    }

    fn after_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.last_layout = None;
        (self.on_change)(&self.content, window, cx);
        self.refresh_completions(cx);
        self.reset_blinking(cx);
        cx.notify();
    }
}

#[cfg(test)]
#[path = "tests/editing.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/history.rs"]
mod history_tests;
