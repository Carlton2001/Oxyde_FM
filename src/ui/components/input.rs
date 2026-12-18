mod completion_menu;
mod composition;
mod editing;
mod field;
mod options;
mod render;
mod selection;
mod variables;
use crate::ui::scale::rem_pixels;
use crate::ui::theme::ThemeContext;
pub(crate) use field::{
    control_frame, field_button, field_button_icon, field_frame, field_icon, field_option,
    password_field, read_only_field, FieldEdge, BAR_FIELD_HEIGHT, FIELD_PADDING,
};
use gpui::prelude::*;
use gpui::*;
pub(crate) use options::{InputAppearance, TextInputOptions};
use unicode_segmentation::*;

actions!(
    input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Home,
        End,
        SelectAll,
        Enter,
        Escape,
        Copy,
        Cut,
        Paste,
        CompletionUp,
        CompletionDown,
        CompletePath
    ]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", CompletionUp, Some("TextInput")),
        KeyBinding::new("down", CompletionDown, Some("TextInput")),
        KeyBinding::new("tab", CompletePath, Some("TextInput")),
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("enter", Enter, Some("TextInput")),
        KeyBinding::new("escape", Escape, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
    ]);
    cx.bind_keys(selection::bindings());
    cx.bind_keys(editing::bindings());
}
pub struct TextInput {
    pub focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    selected_range: std::ops::Range<usize>,
    /// The text an input method is composing, part of `content` until it commits.
    marked_range: Option<std::ops::Range<usize>>,
    selection_anchor: usize,
    selection_reversed: bool,
    is_selecting: bool,
    drag: selection::Drag,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    horizontal_offset: Pixels,
    on_change: Box<dyn Fn(&str, &mut Window, &mut App)>,
    on_enter: Box<dyn Fn(&mut Window, &mut App)>,
    on_escape: Box<dyn Fn(&mut Window, &mut App)>,
    on_context_menu: Box<dyn Fn(Entity<TextInput>, bool, Point<Pixels>, &mut Window, &mut App)>,
    cursor_visible: bool,
    blink_epoch: usize,
    /// A blink timer runs for the current epoch.
    blinking: bool,
    options: TextInputOptions,
    password: bool,
    path_submit: bool,
    path_visibility: (bool, bool),
    /// Text refused by the owner (an unknown path); the frame shows the error until it changes.
    invalid_text: Option<String>,
    completions: Vec<String>,
    completion_index: usize,
    completion_chosen: bool,
    completion_task: Option<Task<()>>,
    /// Set when the completion is replaced: an archive listing stops its worker.
    completion_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    completion_epoch: u64,
    completion_bounds: Option<Bounds<Pixels>>,
    completion_anchor: Option<Bounds<Pixels>>,
    completion_scroll: UniformListScrollHandle,
    completion_pointer: completion_menu::scroll::PointerState,
    history: editing::History,
}

/// A vertically centered bullet for each character, finer than the native disc.
const MASK: char = '•';

fn masked_display_index(content: &str, byte: usize) -> usize {
    content[..byte].chars().count() * MASK.len_utf8()
}

/// A space of a template field, shown as a dot: a separator typed there stays in sight.
const SPACE_MARK: char = '·';

fn spaced_display_index(content: &str, byte: usize) -> usize {
    let spaces = content.as_bytes()[..byte]
        .iter()
        .filter(|it| **it == b' ')
        .count();
    byte + spaces * (SPACE_MARK.len_utf8() - 1)
}

fn spaced_byte_index(content: &str, index: usize) -> usize {
    let mut shown = 0;
    for (byte, character) in content.char_indices() {
        if shown >= index {
            return byte;
        }
        shown += match character {
            ' ' => SPACE_MARK.len_utf8(),
            character => character.len_utf8(),
        };
    }
    content.len()
}

fn completion_parts(text: &str) -> Option<(String, String, char)> {
    if text.contains("://") || text.starts_with("::{") {
        return None;
    }
    let index = text.rfind(std::path::is_separator)?;
    let separator = std::path::MAIN_SEPARATOR;
    Some((
        native_path_text(&text[..=index]),
        text[index + 1..].to_string(),
        separator,
    ))
}

/// What the address bar shows for the network view, as Windows Explorer or Nautilus.
const NETWORK_TEXT: &str = if cfg!(target_os = "windows") {
    "\\\\"
} else {
    "network:///"
};

pub(crate) fn native_path_text(path: &str) -> String {
    if path == "__network_vincinity__" {
        return NETWORK_TEXT.to_string();
    }
    if cfg!(target_os = "windows") && !path.contains("://") && !path.starts_with("::{") {
        path.replace('/', "\\")
    } else {
        path.to_string()
    }
}

/// `~` alone or followed by a separator names the home folder, as in Nautilus.
fn expand_home(text: &str, home: Option<&std::path::Path>) -> String {
    match (text.strip_prefix('~'), home) {
        (Some(rest), Some(home))
            if rest.is_empty() || rest.starts_with(std::path::is_separator) =>
        {
            let rest = rest.trim_start_matches(std::path::is_separator);
            let home = home.to_string_lossy();
            if rest.is_empty() {
                home.into_owned()
            } else {
                format!(
                    "{}{}{rest}",
                    home.trim_end_matches(std::path::is_separator),
                    std::path::MAIN_SEPARATOR
                )
            }
        }
        _ => text.to_string(),
    }
}

pub(crate) fn navigation_path_text(text: &str) -> String {
    let path = native_path_text(&expand_home(
        &variables::expand_variables(trim_path_text(text)),
        dirs::home_dir().as_deref(),
    ));
    if path == NETWORK_TEXT {
        "__network_vincinity__".to_string()
    } else {
        path
    }
}

/// Windows drops the spaces around a name; elsewhere a name may begin or end with one,
/// so only line breaks and tabs go, and spaces before an absolute path. A URI carries
/// its spaces encoded, so it loses those around it too.
fn trim_path_text(text: &str) -> &str {
    if cfg!(target_os = "windows") {
        return text.trim();
    }
    let text = text.trim_matches(['\r', '\n', '\t']);
    let start = text.trim_start_matches(' ');
    if start.contains("://") {
        start.trim_end_matches(' ')
    } else if start.starts_with(['/', '~']) {
        start
    } else {
        text
    }
}

fn completion_matches(name: &str, prefix: &str) -> bool {
    if cfg!(target_os = "windows") {
        name.to_lowercase().starts_with(&prefix.to_lowercase())
    } else {
        name.starts_with(prefix)
    }
}
fn masked_byte_index(content: &str, index: usize) -> usize {
    content
        .char_indices()
        .nth(index / MASK.len_utf8())
        .map_or(content.len(), |(byte, _)| byte)
}

impl TextInput {
    pub fn with_path_submit(mut self, show_hidden: bool, show_system: bool) -> Self {
        self.path_submit = true;
        self.path_visibility = (show_hidden, show_system);
        self
    }

    pub(crate) fn set_path_visibility(
        &mut self,
        show_hidden: bool,
        show_system: bool,
        cx: &mut Context<Self>,
    ) {
        if self.path_submit && self.path_visibility != (show_hidden, show_system) {
            self.path_visibility = (show_hidden, show_system);
            self.refresh_completions(cx);
            cx.notify();
        }
    }

    pub fn password(mut self) -> Self {
        self.password = true;
        self
    }

    /// Shows or masks a password field's characters, as its eye button asks.
    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        if self.password != masked {
            self.password = masked;
            self.last_layout = None;
            cx.notify();
        }
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    /// Marks the current text as refused: the frame takes the error color until it is edited.
    pub fn mark_invalid(&mut self, cx: &mut Context<Self>) {
        if let Some(previous) = &mut self.invalid_text {
            zeroize::Zeroize::zeroize(previous);
        }
        self.invalid_text = Some(self.content.clone());
        cx.notify();
    }

    /// Whether the text shown is the one refused by `mark_invalid`.
    pub(crate) fn is_invalid(&self) -> bool {
        self.invalid_text.as_deref() == Some(self.content.as_str())
    }

    pub fn set_content(&mut self, content: String, cx: &mut Context<Self>) {
        zeroize::Zeroize::zeroize(&mut self.content);
        self.content = content;
        self.history.forget();
        self.marked_range = None;
        self.selected_range = self.content.len()..self.content.len();
        self.selection_anchor = self.content.len();
        self.selection_reversed = false;
        self.last_layout = None;
        cx.notify();
    }

    /// Types `text` at the caret, over the selection.
    pub(crate) fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_selection(text, window, cx);
    }

    /// Puts right what the last edit left, for an owner whose text has parts of its own.
    /// Undo still goes back before that edit.
    pub(crate) fn correct(&mut self, content: String, caret: usize, cx: &mut Context<Self>) {
        self.content = content;
        self.marked_range = None;
        let caret = self.content.floor_char_boundary(caret);
        self.selected_range = caret..caret;
        self.selection_anchor = caret;
        self.selection_reversed = false;
        self.last_layout = None;
        cx.notify();
    }

    fn display_index(&self, byte: usize) -> usize {
        if self.password {
            masked_display_index(&self.content, byte)
        } else if self.shows_spaces() {
            spaced_display_index(&self.content, byte)
        } else {
            byte
        }
    }

    /// Spaces show as dots in a template, where a value's separator is often one.
    fn shows_spaces(&self) -> bool {
        self.options.tokens && !self.password
    }
    pub fn set_placeholder(&mut self, placeholder: SharedString, cx: &mut Context<Self>) {
        if self.placeholder == placeholder {
            return;
        }
        self.placeholder = placeholder;
        cx.notify();
    }

    pub fn new(
        cx: &mut Context<Self>,
        placeholder: impl Into<SharedString>,
        initial_text: String,
        on_change: impl Fn(&str, &mut Window, &mut App) + 'static,
        on_enter: impl Fn(&mut Window, &mut App) + 'static,
        on_escape: impl Fn(&mut Window, &mut App) + 'static,
        on_context_menu: impl Fn(Entity<TextInput>, bool, Point<Pixels>, &mut Window, &mut App)
            + 'static,
        mut options: TextInputOptions,
        window: &mut Window,
    ) -> Self {
        let len = initial_text.len();
        let selected_range = options.initial_selection.take().unwrap_or(len..len);
        let selection_anchor = selected_range.start;
        let focus_handle = cx.focus_handle();

        cx.on_focus(&focus_handle, window, |this, _, cx| {
            this.reset_blinking(cx);
        })
        .detach();

        cx.on_focus_out(&focus_handle, window, |this, _, _, cx| {
            this.blink_epoch += 1;
            this.blinking = false;
            this.cursor_visible = true;
            // Leaving the field keeps the composed text as typed, as a click elsewhere does
            // in native fields: the owner already has it, and the input method no longer
            // delivers its commit once no field is focused.
            this.marked_range = None;
            this.dismiss_completions(cx);
        })
        .detach();

        Self {
            completions: Vec::new(),
            completion_index: 0,
            completion_chosen: false,
            completion_task: None,
            completion_cancel: Default::default(),
            completion_epoch: 0,
            completion_bounds: None,
            completion_anchor: None,
            completion_scroll: UniformListScrollHandle::new(),
            completion_pointer: Default::default(),
            history: Default::default(),
            path_submit: false,
            path_visibility: (false, false),
            invalid_text: None,
            password: false,
            focus_handle,
            content: initial_text,
            placeholder: placeholder.into(),
            selected_range,
            marked_range: None,
            selection_anchor,
            selection_reversed: false,
            is_selecting: false,
            drag: Default::default(),
            last_layout: None,
            last_bounds: None,
            horizontal_offset: px(0.0),
            on_change: Box::new(on_change),
            on_enter: Box::new(on_enter),
            on_escape: Box::new(on_escape),
            on_context_menu: Box::new(on_context_menu),
            cursor_visible: true,
            blink_epoch: 0,
            blinking: false,
            options,
        }
    }

    fn blink_cursors(&mut self, epoch: usize, cx: &mut Context<Self>) {
        if epoch == self.blink_epoch {
            let this_weak = cx.weak_entity();
            cx.spawn(move |_, cx: &mut AsyncApp| {
                let mut cx = cx.clone();
                async move {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                    let _ = this_weak.update(&mut cx, |this, cx| {
                        if epoch == this.blink_epoch {
                            this.cursor_visible = !this.cursor_visible;
                            cx.notify();
                            this.blink_cursors(epoch, cx);
                        }
                    });
                }
            })
            .detach();
        }
    }

    fn reset_blinking(&mut self, cx: &mut Context<Self>) {
        self.restart_blinking(cx);
        cx.notify();
    }

    /// Shows the caret and blinks it from now on.
    fn restart_blinking(&mut self, cx: &mut Context<Self>) {
        self.blink_epoch += 1;
        self.blinking = true;
        self.cursor_visible = true;
        let epoch = self.blink_epoch;
        self.blink_cursors(epoch, cx);
    }

    /// Focus events miss a field created in one window and shown in another, or focused
    /// before its listeners are active: each render starts or stops the blink by the focus
    /// it finds.
    pub(super) fn sync_blinking(&mut self, focused: bool, cx: &mut Context<Self>) {
        if focused && !self.blinking {
            self.restart_blinking(cx);
        } else if !focused && self.blinking {
            self.blink_epoch += 1;
            self.blinking = false;
            self.cursor_visible = true;
        }
    }

    fn byte_offset_for_utf16(&self, utf16_offset: usize) -> usize {
        let mut units = 0;
        for (byte_offset, character) in self.content.char_indices() {
            if units >= utf16_offset {
                return byte_offset;
            }
            let next_units = units + character.len_utf16();
            if utf16_offset < next_units {
                return byte_offset;
            }
            units = next_units;
        }
        self.content.len()
    }

    /// A range from the system, ordered even when it comes reversed.
    fn range_from_utf16(&self, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
        let (start, end) = (
            self.byte_offset_for_utf16(range.start),
            self.byte_offset_for_utf16(range.end),
        );
        start.min(end)..start.max(end)
    }

    fn utf16_offset_for_byte(&self, byte_offset: usize) -> usize {
        let byte_offset = byte_offset.min(self.content.len());
        let boundary = (0..=byte_offset)
            .rev()
            .find(|offset| self.content.is_char_boundary(*offset))
            .unwrap_or(0);
        self.content[..boundary].encode_utf16().count()
    }

    fn range_to_utf16(&self, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
        self.utf16_offset_for_byte(range.start)..self.utf16_offset_for_byte(range.end)
    }

    fn byte_index_for_position(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (&self.last_bounds, &self.last_layout) else {
            return 0;
        };
        let index = line.closest_index_for_x(position.x - bounds.left() + self.horizontal_offset);
        if self.password {
            masked_byte_index(&self.content, index)
        } else if self.shows_spaces() {
            spaced_byte_index(&self.content, index)
        } else {
            // The layout may predate the last keystroke: never land inside a character.
            self.content.floor_char_boundary(index)
        }
    }

    fn select_word_at(&mut self, byte_index: usize) {
        // A masked field hides its word boundaries: select everything.
        if self.password {
            self.selected_range = 0..self.content.len();
            self.selection_anchor = 0;
            self.selection_reversed = false;
            return;
        }
        if self.content.is_empty() {
            self.selected_range = 0..0;
            self.selection_anchor = 0;
            return;
        }
        let chars: Vec<(usize, char)> = self.content.char_indices().collect();
        let char_index = chars
            .iter()
            .position(|(start, character)| {
                let end = *start + character.len_utf8();
                byte_index >= *start && byte_index < end
            })
            .unwrap_or_else(|| chars.len().saturating_sub(1));
        let is_word = |character: char| character.is_alphanumeric() || character == '_';
        let selected_char = chars[char_index].1;
        let mut start = char_index;
        let mut end = char_index + 1;
        if is_word(selected_char) {
            while start > 0 && is_word(chars[start - 1].1) {
                start -= 1;
            }
            while end < chars.len() && is_word(chars[end].1) {
                end += 1;
            }
        }
        let byte_start = chars[start].0;
        let byte_end = chars
            .get(end)
            .map(|(offset, _)| *offset)
            .unwrap_or(self.content.len());
        self.selected_range = byte_start..byte_end;
        self.selection_anchor = byte_start;
        self.selection_reversed = false;
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Keep text selection clicks from reaching parent rows (for example, the
        // file list row hosting the inline rename field).
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        let index = self.byte_index_for_position(event.position);
        if event.click_count >= 3 {
            self.selected_range = 0..self.content.len();
            self.selection_anchor = 0;
            self.selection_reversed = false;
            self.is_selecting = false;
        } else if event.click_count == 2 {
            self.select_word_at(index);
            self.is_selecting = false;
        } else if event.modifiers.shift {
            let anchor = self.selection_anchor;
            self.selected_range = anchor.min(index)..anchor.max(index);
            self.selection_reversed = index < anchor;
            self.is_selecting = true;
        } else {
            self.selection_anchor = index;
            self.selected_range = index..index;
            self.selection_reversed = false;
            self.is_selecting = true;
        }
        self.reset_blinking(cx);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.end_drag();
    }

    fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let input = cx.entity();
        let position = crate::ui::components::popup::owner_point(window, cx, event.position);
        crate::ui::components::popup::with_owner(window, cx, |window, cx| {
            (self.on_context_menu)(
                input,
                self.has_selection() && !self.password,
                position,
                window,
                cx,
            )
        });
    }

    pub fn has_selection(&self) -> bool {
        !self.selected_range.is_empty()
    }

    pub fn copy_selected_text(&self, cx: &mut Context<Self>) {
        // A masked field never gives its text to the clipboard.
        if self.password {
            return;
        }
        if let Some(text) = self.content.get(self.selected_range.clone()) {
            if !text.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
            }
        }
    }

    pub fn cut_selected_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.password {
            self.copy_selected_text(cx);
            self.replace_selection("", window, cx);
        }
    }

    pub fn paste_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = text.replace(['\r', '\n'], " ");
            self.replace_selection(&text, window, cx);
        }
    }

    /// Replaces the selection with `text`, as typing over it does.
    fn replace_selection(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.selected_range.clone();
        self.splice(range.clone(), text);
        let caret = range.start + text.len();
        self.selected_range = caret..caret;
        self.selection_anchor = caret;
        self.selection_reversed = false;
        self.is_selecting = false;
        (self.on_change)(&self.content, window, cx);
        self.refresh_completions(cx);
        self.reset_blinking(cx);
    }

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_anchor = 0;
        self.selection_reversed = false;
        self.reset_blinking(cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_selected_text(cx);
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.cut_selected_text(window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_from_clipboard(window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all_text(cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..0;
        self.selection_anchor = 0;
        self.selection_reversed = false;
        self.reset_blinking(cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_anchor = end;
        self.selection_reversed = false;
        self.reset_blinking(cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing to erase: no change to announce (a filter would sort the list again).
        if self.selected_range.is_empty() && self.selected_range.start == 0 {
            self.reset_blinking(cx);
            return;
        }
        if self.selected_range.is_empty() && self.selected_range.start > 0 {
            let prev = self
                .content
                .grapheme_indices(true)
                .rev()
                .find(|(i, _)| *i < self.selected_range.start)
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.splice(prev..self.selected_range.start, "");
            self.selected_range = prev..prev;
            self.selection_anchor = prev;
            self.selection_reversed = false;
        } else {
            let cursor = self.selected_range.start;
            self.splice(self.selected_range.clone(), "");
            self.selected_range = cursor..cursor;
            self.selection_anchor = cursor;
            self.selection_reversed = false;
        }
        (self.on_change)(&self.content, window, cx);
        self.refresh_completions(cx);
        self.reset_blinking(cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() && self.selected_range.end >= self.content.len() {
            self.reset_blinking(cx);
            return;
        }
        if self.selected_range.is_empty() && self.selected_range.end < self.content.len() {
            let next = self
                .content
                .grapheme_indices(true)
                .find(|(i, _)| *i > self.selected_range.start)
                .map(|(i, _)| i)
                .unwrap_or(self.content.len());
            self.splice(self.selected_range.start..next, "");
            self.selected_range = self.selected_range.start..self.selected_range.start;
            self.selection_anchor = self.selected_range.start;
            self.selection_reversed = false;
        } else {
            let cursor = self.selected_range.start;
            self.splice(self.selected_range.clone(), "");
            self.selected_range = cursor..cursor;
            self.selection_anchor = cursor;
            self.selection_reversed = false;
        }
        (self.on_change)(&self.content, window, cx);
        self.refresh_completions(cx);
        self.reset_blinking(cx);
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.completion_chosen {
            if let Some(path) = self.completions.get(self.completion_index).cloned() {
                self.remember_text();
                self.content = path;
                self.marked_range = None;
                let end = self.content.len();
                self.selected_range = end..end;
                self.selection_anchor = end;
                self.selection_reversed = false;
                self.last_layout = None;
                (self.on_change)(&self.content, window, cx);
            }
        }
        self.dismiss_completions(cx);
        (self.on_enter)(window, cx);
    }

    fn escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if !self.completions.is_empty() {
            self.dismiss_completions(cx);
            return;
        }
        // A search field empties first, as GTK's and Windows' do; Escape again then
        // does what the field's owner asks.
        if self.options.search && !self.content.is_empty() {
            self.clear(window, cx);
            return;
        }
        (self.on_escape)(window, cx);
    }

    /// Empties the field, as its clear button does, and tells its owner.
    pub(crate) fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remember_text();
        zeroize::Zeroize::zeroize(&mut self.content);
        self.marked_range = None;
        self.selected_range = 0..0;
        self.selection_anchor = 0;
        self.selection_reversed = false;
        self.last_layout = None;
        (self.on_change)("", window, cx);
        cx.notify();
    }

    fn dismiss_completions(&mut self, cx: &mut Context<Self>) {
        self.completion_epoch += 1;
        self.completion_task = None;
        self.completion_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.completion_chosen = false;
        if !self.completions.is_empty() {
            self.completions.clear();
            cx.notify();
        }
    }

    fn refresh_completions(&mut self, cx: &mut Context<Self>) {
        if !self.path_submit {
            return;
        }
        self.completion_epoch += 1;
        self.completion_task = None;
        self.completion_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.completions.clear();
        self.completion_index = 0;
        self.completion_chosen = false;
        if self.marked_range.is_some() {
            return;
        }
        let text = self.content.clone();
        let Some((parent, prefix, separator)) = completion_parts(&text) else {
            return;
        };
        let epoch = self.completion_epoch;
        let (show_hidden, show_system) = self.path_visibility;
        self.completion_cancel = Default::default();
        let cancelled = self.completion_cancel.clone();
        let entity = cx.weak_entity();
        self.completion_task = Some(cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(150))
                    .await;
                // Listed at the variables' values, suggested with them as typed.
                let listed = expand_home(
                    &variables::expand_variables(&parent),
                    dirs::home_dir().as_deref(),
                );
                // Unsorted: only the few matching folders are sorted, below.
                let result = oxyde_lib::commands::io::list_dir_unsorted_until(
                    listed,
                    Some(show_hidden),
                    Some(show_system),
                    cancelled,
                )
                .await;
                let paths = cx
                    .background_executor()
                    .spawn(async move {
                        let mut paths = result
                            .map(|entries| {
                                entries
                                    .into_iter()
                                    .filter(|entry| {
                                        entry.is_dir && completion_matches(&entry.name, &prefix)
                                    })
                                    .map(|entry| format!("{}{}{}", parent, entry.name, separator))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                        paths.sort_by_cached_key(|path| path.to_lowercase());
                        paths
                    })
                    .await;
                let _ = entity.update(&mut cx, |input, cx| {
                    if input.completion_epoch == epoch && input.content == text {
                        input.completions = paths;
                        input
                            .completion_scroll
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(point(px(0.0), px(0.0)));
                        cx.notify();
                    }
                });
            }
        }));
    }

    fn completion_up(&mut self, _: &CompletionUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.completions.is_empty() {
            cx.propagate();
            return;
        }
        self.completion_index =
            (self.completion_index + self.completions.len() - 1) % self.completions.len();
        self.completion_chosen = true;
        self.completion_scroll
            .scroll_to_item(self.completion_index, ScrollStrategy::Top);
        cx.notify();
    }

    fn completion_down(&mut self, _: &CompletionDown, _: &mut Window, cx: &mut Context<Self>) {
        if self.completions.is_empty() {
            cx.propagate();
            return;
        }
        self.completion_index = (self.completion_index + 1) % self.completions.len();
        self.completion_chosen = true;
        self.completion_scroll
            .scroll_to_item(self.completion_index, ScrollStrategy::Bottom);
        cx.notify();
    }

    fn complete_path(&mut self, _: &CompletePath, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.completions.get(self.completion_index).cloned() else {
            cx.propagate();
            return;
        };
        self.accept_completion(path, window, cx);
    }

    fn accept_completion(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.remember_text();
        self.content = path;
        self.marked_range = None;
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_anchor = end;
        self.selection_reversed = false;
        (self.on_change)(&self.content, window, cx);
        window.focus(&self.focus_handle, cx);
        self.refresh_completions(cx);
        self.reset_blinking(cx);
    }

    fn submit_on_outside_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button == MouseButton::Left {
            if !self.completions.is_empty()
                && self
                    .completion_bounds
                    .is_some_and(|bounds| bounds.contains(&event.position))
            {
                return;
            }
            (self.on_enter)(window, cx);
        }
    }

    fn move_left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            self.selected_range = self.selected_range.start..self.selected_range.start;
            self.selection_anchor = self.selected_range.start;
            self.selection_reversed = false;
            self.reset_blinking(cx);
        } else if self.selected_range.start > 0 {
            let prev = self
                .content
                .grapheme_indices(true)
                .rev()
                .find(|(i, _)| *i < self.selected_range.start)
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.selected_range = prev..prev;
            self.selection_anchor = prev;
            self.selection_reversed = false;
            self.reset_blinking(cx);
        }
    }

    fn move_right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            self.selected_range = self.selected_range.end..self.selected_range.end;
            self.selection_anchor = self.selected_range.start;
            self.selection_reversed = false;
            self.reset_blinking(cx);
        } else if self.selected_range.end < self.content.len() {
            let next = self
                .content
                .grapheme_indices(true)
                .find(|(i, _)| *i > self.selected_range.start)
                .map(|(i, _)| i)
                .unwrap_or(self.content.len());
            self.selected_range = next..next;
            self.selection_anchor = next;
            self.selection_reversed = false;
            self.reset_blinking(cx);
        }
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        actual_range: &mut Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(range_utf16);
        actual_range.replace(self.range_to_utf16(range.clone()));
        if self.password {
            return None;
        }
        self.content.get(range).map(|s| s.to_string())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(self.selected_range.clone()),
            reversed: self.selection_reversed,
        })
    }
    fn marked_text_range(
        &self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        self.marked_range
            .clone()
            .map(|range| self.range_to_utf16(range))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.ime_unmark(cx);
    }
    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<std::ops::Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ime_commit(range_utf16, new_text, window, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<std::ops::Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<std::ops::Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ime_compose(range_utf16, new_text, new_selected_range_utf16, window, cx);
    }
    fn bounds_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let Some(line) = self.last_layout.as_ref() else {
            return Some(bounds);
        };
        let range = self.range_from_utf16(range_utf16);
        Some(Bounds::from_corners(
            point(
                bounds.left() + line.x_for_index(self.display_index(range.start))
                    - self.horizontal_offset,
                bounds.top(),
            ),
            point(
                bounds.left() + line.x_for_index(self.display_index(range.end))
                    - self.horizontal_offset,
                bounds.bottom(),
            ),
        ))
    }
    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let line = self.last_layout.as_ref()?;
        let bounds = self.last_bounds.as_ref()?;
        let index = line.closest_index_for_x(point.x - bounds.left() + self.horizontal_offset);
        let byte_index = if self.password {
            masked_byte_index(&self.content, index)
        } else if self.shows_spaces() {
            spaced_byte_index(&self.content, index)
        } else {
            index
        };
        Some(self.utf16_offset_for_byte(byte_index))
    }
}

struct TextInputElement {
    input: Entity<TextInput>,
}

impl Element for TextInputElement {
    type RequestLayoutState = ();
    type PrepaintState = (Option<ShapedLine>, Option<Bounds<Pixels>>);

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        // The flex wrapper has auto height. A percentage height resolves to zero
        // here and would make the text's content mask empty.
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let content = if input.content.is_empty() {
            input.placeholder.clone()
        } else {
            if input.password {
                MASK.to_string()
                    .repeat(input.content.chars().count())
                    .into()
            } else if input.shows_spaces() {
                input
                    .content
                    .replace(' ', SPACE_MARK.encode_utf8(&mut [0; 4]))
                    .into()
            } else {
                input.content.clone().into()
            }
        };
        let selected_range = input.display_index(input.selected_range.start)
            ..input.display_index(input.selected_range.end);
        let style = window.text_style();
        let selection_background = cx.theme().accent;
        let selection_foreground = cx.theme().text_on_accent;
        let color = if input.content.is_empty() {
            cx.theme().text_muted
        } else {
            style.color
        };

        let accent = cx.theme().accent;
        let muted = cx.theme().text_muted;
        let run = |len: usize, selected: bool, composing: bool, token: bool, mark: bool| {
            let color = if selected {
                selection_foreground
            } else if token {
                accent
            } else if mark {
                muted
            } else {
                color
            };
            TextRun {
                len,
                font: style.font(),
                color,
                background_color: selected.then_some(selection_background),
                underline: composing.then_some(UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.0),
                    wavy: false,
                }),
                strikethrough: None,
            }
        };
        let runs: Vec<TextRun> =
            if input.content.is_empty() {
                vec![run(content.len(), false, false, false, false)]
            } else {
                // Where each space's dot starts in the line shown.
                let marks: Vec<usize> = if input.shows_spaces() {
                    let spaces = input.content.match_indices(' ');
                    spaces.map(|(byte, _)| input.display_index(byte)).collect()
                } else {
                    Vec::new()
                };
                let marked = input
                    .marked_range
                    .as_ref()
                    .map(|range| input.display_index(range.start)..input.display_index(range.end));
                composition::spans(content.len(), &selected_range, marked.as_ref())
                    .into_iter()
                    .scan(0, |start, span| {
                        let range = *start..*start + span.len;
                        *start = range.end;
                        Some((range, span))
                    })
                    .flat_map(|(range, span)| {
                        let tokens = input.options.tokens && !input.password;
                        let mut start = range.start;
                        let mut pieces = Vec::new();
                        for (len, token) in composition::tokens(&content, range, tokens) {
                            let piece = start..start + len;
                            start += len;
                            if token {
                                pieces.push((len, span.selected, span.composing, true, false));
                                continue;
                            }
                            let marked = composition::marks(piece, &marks, SPACE_MARK.len_utf8());
                            pieces.extend(marked.into_iter().map(|(len, mark)| {
                                (len, span.selected, span.composing, false, mark)
                            }));
                        }
                        pieces
                    })
                    .map(|(len, selected, composing, token, mark)| {
                        run(len, selected, composing, token, mark)
                    })
                    .collect()
            };

        let line = window.text_system().shape_line(
            content.clone(),
            style.font_size.to_pixels(window.rem_size()),
            &runs,
            None,
        );

        let caret = if input.selection_reversed {
            input.selected_range.start
        } else {
            input.selected_range.end
        };
        let offset = if input.focus_handle.is_focused(window) {
            horizontal_scroll_offset(
                input.horizontal_offset,
                line.x_for_index(input.display_index(caret)),
                line.width,
                bounds.size.width,
                rem_pixels(rems(0.09375)),
            )
        } else {
            px(0.0)
        };
        self.input
            .update(cx, |input, _| input.horizontal_offset = offset);

        (Some(line), Some(bounds))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        (line, _): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let input_handle = self.input.clone();
        let focus_handle = input_handle.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, input_handle.clone()),
            cx,
        );
        selection::follow_drag(&input_handle, window, cx);

        if let Some(line) = line.take() {
            let line_h = window.line_height();
            let y_offset = (bounds.size.height - line_h) / 2.0;

            let input = input_handle.read(cx);
            let selected_range = input.selected_range.clone();
            let cursor_visible = input.cursor_visible;
            let cursor_index = input.display_index(if input.selection_reversed {
                selected_range.start
            } else {
                selected_range.end
            });
            let offset = input.horizontal_offset;
            // Scrolled text is clipped sideways only: a fallback font (CJK) lays the line out
            // taller than the field, and the composition's underline falls below it.
            let mask = Bounds::from_corners(
                point(bounds.left(), bounds.top() - line_h),
                point(bounds.right(), bounds.bottom() + line_h),
            );
            window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                // A lost device or a full atlas skips this frame's text instead of ending Oxyde.
                if !selected_range.is_empty() {
                    if let Err(error) = line.paint_background(
                        bounds.origin + point(-offset, y_offset),
                        line_h,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    ) {
                        log::warn!("Cannot paint the input selection: {error}");
                    }
                }
                if let Err(error) = line.paint(
                    bounds.origin + point(-offset, y_offset),
                    line_h,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                ) {
                    log::warn!("Cannot paint the input text: {error}");
                }
                if focus_handle.is_focused(window) && cursor_visible && selected_range.is_empty() {
                    let cursor_x = line.x_for_index(cursor_index);
                    let cursor_h = line_h * 0.8;
                    let cursor_y = bounds.top() + y_offset + (line_h - cursor_h) / 2.0;
                    window.paint_quad(fill(
                        Bounds::new(
                            point(bounds.left() + cursor_x - offset, cursor_y),
                            size(rem_pixels(rems(0.09375)), cursor_h),
                        ),
                        cx.theme().accent,
                    ));
                }
            });

            input_handle.update(cx, |input, _| {
                input.last_layout = Some(line);
                input.last_bounds = Some(bounds);
            });
        }
    }
}

// A password typed in the field leaves no copy in the memory it frees.
impl Drop for TextInput {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.content);
        if let Some(invalid) = &mut self.invalid_text {
            zeroize::Zeroize::zeroize(invalid);
        }
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
#[path = "input/tests/spaces.rs"]
mod spaces_tests;

#[cfg(test)]
mod password_tests {
    use super::{masked_byte_index, masked_display_index, MASK};
    #[::core::prelude::v1::test]
    fn masked_unicode_selection_and_caret_round_trip_to_original_byte_boundaries() {
        for content in ["", "secret", "été🔑密碼", "a\u{301}🔒"] {
            for (index, (byte, _)) in content.char_indices().enumerate() {
                let display = index * MASK.len_utf8();
                assert_eq!(masked_display_index(content, byte), display);
                assert_eq!(masked_byte_index(content, display), byte);
            }
            let end = content.chars().count() * MASK.len_utf8();
            assert_eq!(masked_display_index(content, content.len()), end);
            assert_eq!(masked_byte_index(content, end), content.len());
            assert_eq!(
                masked_byte_index(content, end + MASK.len_utf8()),
                content.len()
            );
        }
    }
}

#[cfg(test)]
mod completion_tests {
    use super::completion_parts;

    #[::core::prelude::v1::test]
    fn splits_native_roots_and_unicode_prefixes() {
        #[cfg(target_os = "windows")]
        let windows = [
            ("C:\\Us", "C:\\", "Us"),
            ("\\\\server\\share\\Do", "\\\\server\\share\\", "Do"),
        ];
        // `\` belongs to the name outside Windows.
        #[cfg(not(target_os = "windows"))]
        let windows = [("/x/a\\b", "/x/", "a\\b")];
        for (text, parent, prefix) in [
            ("C:/Users/été", "C:/Users/", "été"),
            ("/usr/", "/usr/", ""),
            ("/é", "/", "é"),
        ]
        .into_iter()
        .chain(windows)
        {
            assert_eq!(
                completion_parts(text),
                Some((
                    super::native_path_text(parent),
                    prefix.into(),
                    std::path::MAIN_SEPARATOR
                ))
            );
        }
        for text in ["", "C:", "search://query", "trash://", "::{shell}"] {
            assert!(completion_parts(text).is_none());
        }
    }

    #[::core::prelude::v1::test]
    fn tilde_names_home_only_before_a_separator() {
        let home = std::path::Path::new(if cfg!(target_os = "windows") {
            r"C:\Users\a"
        } else {
            "/home/a"
        });
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(super::expand_home("~", Some(home)), home.to_string_lossy());
        assert_eq!(
            super::expand_home("~/Docs", Some(home)),
            format!("{}{sep}Docs", home.display())
        );
        assert_eq!(
            super::expand_home(&format!("~{sep}"), Some(home)),
            home.to_string_lossy()
        );
        assert_eq!(super::expand_home("~bob", Some(home)), "~bob");
        assert_eq!(super::expand_home("/x/~", Some(home)), "/x/~");
        assert_eq!(super::expand_home("~", None), "~");
    }

    #[::core::prelude::v1::test]
    fn native_display_preserves_virtual_paths_and_unc_roots() {
        let network = if cfg!(target_os = "windows") {
            "\\\\"
        } else {
            "network:///"
        };
        assert_eq!(super::native_path_text("__network_vincinity__"), network);
        assert_eq!(
            super::navigation_path_text(&format!(" {network} ")),
            "__network_vincinity__"
        );
        assert_eq!(super::navigation_path_text("\\\\SERVEUR"), "\\\\SERVEUR");
        assert_eq!(
            super::navigation_path_text("\\\\SERVEUR\\Partage commun"),
            "\\\\SERVEUR\\Partage commun"
        );
        assert_eq!(
            super::navigation_path_text("smb://SERVEUR/"),
            "smb://SERVEUR/"
        );
        if !cfg!(target_os = "windows") {
            assert_eq!(
                super::trim_path_text("  /home/a/dossier \n"),
                "/home/a/dossier "
            );
            assert_eq!(super::trim_path_text(" nom "), " nom ");
            assert_eq!(super::trim_path_text(" smb://SERVEUR/ "), "smb://SERVEUR/");
        } else {
            assert_eq!(super::trim_path_text(" C:\\Users "), "C:\\Users");
        }
        assert_eq!(super::native_path_text("trash://"), "trash://");
        assert_eq!(super::native_path_text("search://query"), "search://query");
        if cfg!(target_os = "windows") {
            assert_eq!(super::native_path_text("C:/Users/été"), "C:\\Users\\été");
            assert_eq!(
                super::native_path_text("//server/share/folder"),
                "\\\\server\\share\\folder"
            );
        } else {
            assert_eq!(super::native_path_text("/usr/local"), "/usr/local");
        }
    }
}

/// Keep the active end of the selection visible without moving the text unnecessarily.
fn horizontal_scroll_offset(
    previous: Pixels,
    caret: Pixels,
    text_width: Pixels,
    viewport: Pixels,
    caret_width: Pixels,
) -> Pixels {
    let available = (viewport - caret_width).max(px(0.0));
    let maximum = (text_width - available).max(px(0.0));
    let mut offset = previous.min(maximum).max(px(0.0));
    if caret < offset {
        offset = caret;
    } else if caret > offset + available {
        offset = caret - available;
    }
    offset.min(maximum).max(px(0.0))
}

#[cfg(test)]
mod horizontal_scroll_tests {
    use super::horizontal_scroll_offset;
    use gpui::px;
    #[::core::prelude::v1::test]
    fn long_text_follows_caret_and_clamps_after_resize_or_deletion() {
        let scroll = |previous, caret, text, viewport| {
            horizontal_scroll_offset(px(previous), px(caret), px(text), px(viewport), px(2.0))
                .as_f32()
        };
        assert_eq!(scroll(0.0, 300.0, 300.0, 100.0), 202.0);
        assert_eq!(scroll(202.0, 250.0, 300.0, 100.0), 202.0);
        assert_eq!(scroll(202.0, 0.0, 300.0, 100.0), 0.0);
        assert_eq!(scroll(202.0, 20.0, 20.0, 100.0), 0.0);
        assert_eq!(scroll(202.0, 300.0, 300.0, 400.0), 0.0);
        assert_eq!(scroll(0.0, 300.0, 300.0, 0.0), 300.0);
    }
}
