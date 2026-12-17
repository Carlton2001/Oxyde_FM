//! A text field whose text may be a regular expression: its switch, its face, and the help
//! that types what expressions are made of. The caller owns the field, the switch and the
//! list the help opens.
use super::dropdown::{DropdownItem, IconName};
use super::input::{self, FieldEdge, TextInput};
use super::tooltip::{NativeTooltipExt, Tooltip};
use crate::ui::app::{OxydeApp, ToastKind};
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// The face of expressions, in fields and in their help.
pub(crate) const MONOSPACE: &str = "JetBrains Mono";

const SITE: &str = "regex101.com";

/// What the help of a field lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Syntax {
    /// `*` and `?` in a name, without a regular expression.
    Wildcards,
    Search,
    /// A search whose parts the replacement can take up.
    Replace,
}

/// The pattern typed and its meaning; nothing is a separator.
type Entry = Option<(&'static str, Message)>;

const WILDCARDS: [Entry; 2] = [
    Some(("*", Message::PatternAnySequence)),
    Some(("?", Message::PatternOneChar)),
];

const REGEX: [Entry; 16] = [
    Some((".", Message::PatternOneChar)),
    Some((r"\d", Message::PatternDigit)),
    Some((r"\s", Message::PatternSpace)),
    Some((r"\.", Message::PatternLiteralDot)),
    Some(("[abc]", Message::PatternOneOf)),
    Some(("[^abc]", Message::PatternNoneOf)),
    None,
    Some((".*", Message::PatternAnySequence)),
    Some(("+", Message::PatternOneOrMore)),
    Some(("?", Message::PatternOptional)),
    Some(("{4}", Message::PatternCount)),
    None,
    Some(("^", Message::PatternStart)),
    Some(("$", Message::PatternEnd)),
    Some(("|", Message::PatternEitherOr)),
    GROUP,
];

const GROUP: Entry = Some(("(.+)", Message::PatternGroup));

/// The switch at the start of the field.
pub(crate) fn switch(id: impl Into<ElementId>, regex: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    input::field_option(id, FieldEdge::Leading, regex, theme)
        .child(input::field_button_icon("icons/regex.svg", regex, theme))
        .fixed_tooltip(Tooltip::text(cx.i18n().text(Message::Regex)))
}

/// An example for an empty name field, whose usual one shows a wildcard.
pub(crate) const EXAMPLE: &str = r"\.(jpg|png)$";

/// The button at the end of the field, opening the list of [`help_items`]. While `open`,
/// the list may cover it and stands for its tooltip.
pub(crate) fn help_button(
    id: impl Into<ElementId>,
    syntax: Syntax,
    open: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let tooltip = match syntax {
        Syntax::Wildcards => Message::WildcardsHelp,
        Syntax::Search | Syntax::Replace => Message::RegexHelp,
    };
    let icon = "icons/circle-question-mark.svg";
    input::field_option(id, FieldEdge::Trailing, false, theme)
        .child(input::field_button_icon(icon, false, theme))
        .when(!open, |button| {
            button.fixed_tooltip(Tooltip::text(cx.i18n().text(tooltip)))
        })
}

/// The editor, filling the frame between the two; an expression reads in [`MONOSPACE`].
pub(crate) fn editor(input: &Entity<TextInput>, regex: bool) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .font_family(if regex { MONOSPACE } else { "Inter" })
        .child(input.clone())
}

/// Types a text at the caret of a field. From outside the owner's own update: the field
/// tells its window what it became.
pub(crate) fn insertion(
    label: impl Into<String>,
    text: String,
    input: Option<Entity<TextInput>>,
) -> DropdownItem {
    DropdownItem::new(label, move |window, cx| {
        let Some(input) = input.clone() else {
            return;
        };
        let text = text.clone();
        let owner = super::popup::owner(window, cx).unwrap_or_else(|| window.window_handle());
        cx.defer(move |cx| {
            let _ = owner.update(cx, |_, window, cx| {
                let focus = input.read(cx).focus_handle.clone();
                input.update(cx, |input, cx| input.insert_text(&text, window, cx));
                window.focus(&focus, cx);
            });
        });
    })
}

/// What the field's text is made of; a press types it there.
pub(crate) fn help_items(
    syntax: Syntax,
    input: &Entity<TextInput>,
    app: &WeakEntity<OxydeApp>,
    cx: &App,
) -> Vec<DropdownItem> {
    let entries: &[Entry] = match syntax {
        Syntax::Wildcards => &WILDCARDS,
        Syntax::Search | Syntax::Replace => &REGEX,
    };
    let entries = entries.iter();
    let entries = entries.filter(|entry| syntax == Syntax::Replace || **entry != GROUP);
    let mut items: Vec<DropdownItem> = entries
        .map(|entry| {
            let Some((pattern, message)) = *entry else {
                return DropdownItem::separator();
            };
            let shown = if pattern == "{4}" { "{n}" } else { pattern };
            let label = cx.i18n().text(message);
            insertion(label, pattern.to_owned(), Some(input.clone())).icon(IconName::Pattern(shown))
        })
        .collect();
    if syntax != Syntax::Wildcards {
        let app = app.clone();
        let link = DropdownItem::new(SITE, move |_, cx| open_site(app.clone(), cx));
        items.push(DropdownItem::separator());
        items.push(link.icon(IconName::ExternalLink));
    }
    items
}

/// No browser to open the link: the main window says so.
fn open_site(app: WeakEntity<OxydeApp>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let open = async { oxyde_lib::platform::platform().open_item(&format!("https://{SITE}")) };
        if let Err(error) = cx.background_spawn(open).await {
            let _ = app.update(cx, |app, cx| {
                app.toast(ToastKind::Error, Message::OpenItemFailed, error, 0, cx);
            });
        }
    })
    .detach();
}

#[cfg(test)]
#[path = "tests/regex_field.rs"]
mod tests;
