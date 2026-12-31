//! What the window asks or tells over the list, one thing at a time.
use super::library::Composed;
use super::sources::Depth;
use super::BatchRenameWindow;
use crate::components::dialog;
use crate::elements::button::ButtonVariant;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_core::utils::path_text;
use oxyde_fs::commands::batch_rename::Failure;
use std::path::{Path, PathBuf};

/// Examples and paths shown; the rest is counted.
const SHOWN: usize = 3;

pub(super) enum Banner {
    /// The panel's new selection, while the list already has entries.
    Pending(Vec<PathBuf>),
    /// The panel's selection cannot be renamed where it is.
    Refused,
    /// Entries that did not join the list.
    Left {
        known: usize,
        /// Hidden as the panel hides them, in the folders walked.
        hidden: usize,
        refused: Vec<(PathBuf, String)>,
    },
    /// The batch changes extensions: asked once, with examples.
    Extensions,
    /// Emptying the list loses the corrections typed.
    Clear,
    /// A saved recipe already has the name typed.
    Replace(String),
    /// The rules, options and corrections went back to those of a new window.
    Reset(Box<Composed>),
    Failed(Report),
    /// Lines of a list of names that found no row, and rows that found no line.
    Names {
        ignored: usize,
        short: usize,
    },
    Unread(String),
    Unsaved(String),
}

/// What became of a batch that stopped.
pub(super) struct Report {
    cancelled: bool,
    stale: bool,
    unprotected: bool,
    error: String,
    path: String,
    restored: usize,
    left: Vec<(String, String)>,
}

fn shown(path: &Path) -> String {
    path_text::display(&path_text::encode(path)).to_string()
}

/// The last part of a path shown: the whole path would hide the reason after it.
fn short(path: &str) -> &str {
    let name = path.rsplit(std::path::is_separator).next();
    name.filter(|name| !name.is_empty()).unwrap_or(path)
}

impl Report {
    pub(super) fn new(failure: &Failure) -> Self {
        let left = failure.left.iter();
        Self {
            cancelled: failure.cancelled(),
            stale: failure.stale(),
            unprotected: failure.unprotected(),
            error: failure.error.to_string(),
            path: shown(&failure.path),
            restored: failure.restored,
            left: left.map(|(from, to)| (shown(from), shown(to))).collect(),
        }
    }

    /// The whole report, to copy.
    pub(super) fn text(&self) -> String {
        let mut text = format!("{}\n{}", self.path, self.error);
        for (from, to) in &self.left {
            text.push_str(&format!("\n{from} → {to}"));
        }
        text
    }
}

type Answer = Box<dyn Fn(&mut BatchRenameWindow, &mut Window, &mut Context<BatchRenameWindow>)>;

impl BatchRenameWindow {
    /// Empties the list, asking first when names were typed by hand.
    pub(super) fn ask_clear(&mut self, cx: &mut Context<Self>) {
        if self.manual.is_empty() {
            self.clear(cx);
        } else {
            self.banner = Some(Banner::Clear);
        }
        cx.notify();
    }

    pub(super) fn render_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = *cx.theme();
        let i18n = cx.i18n();
        let text = |message| i18n.text(message);
        let counted = |message, count: usize| {
            let mut args = FluentArgs::new();
            args.set("count", count as i64);
            args.set("number", self.number(count, cx));
            i18n.text_with_args(message, &args)
        };
        let explained = |message, error: &str| {
            let mut args = FluentArgs::new();
            args.set("error", crate::format::error_detail(error, i18n));
            i18n.text_with_args(message, &args)
        };
        let mut details: Vec<String> = Vec::new();
        let mut buttons: Vec<(Message, ButtonVariant, Answer)> = Vec::new();
        let dismiss = |message| -> (Message, ButtonVariant, Answer) {
            (
                message,
                ButtonVariant::Secondary,
                Box::new(|this, _, cx| {
                    this.banner = None;
                    cx.notify();
                }),
            )
        };
        let title = match self.banner.as_ref()? {
            Banner::Pending(paths) => {
                buttons.push(dismiss(Message::BatchKeepList));
                buttons.push((
                    Message::BatchAdd,
                    ButtonVariant::Primary,
                    Box::new(|this, _, cx| {
                        if let Some(Banner::Pending(paths)) = this.banner.take() {
                            this.add(paths, Depth::Itself, cx);
                        }
                    }),
                ));
                counted(Message::BatchPending, paths.len())
            }
            Banner::Names { ignored, short } => {
                buttons.push(dismiss(Message::Close));
                let lines = [
                    (*ignored, Message::BatchNamesIgnored),
                    (*short, Message::BatchNamesShort),
                ];
                let lines = lines.into_iter().filter(|(count, _)| *count > 0);
                let lines = lines.map(|(count, message)| counted(message, count).to_string());
                lines.collect::<Vec<_>>().join(" ").into()
            }
            Banner::Refused => {
                buttons.push(dismiss(Message::Close));
                text(Message::BatchRefused)
            }
            Banner::Left {
                known,
                hidden,
                refused,
            } => {
                buttons.push(dismiss(Message::Close));
                let mut lines = Vec::new();
                if *known > 0 {
                    lines.push(counted(Message::BatchKnown, *known).to_string());
                }
                if *hidden > 0 {
                    lines.push(counted(Message::BatchHiddenSkipped, *hidden).to_string());
                }
                if !refused.is_empty() {
                    lines.push(counted(Message::BatchNotAdded, refused.len()).to_string());
                }
                for (path, error) in refused.iter().take(SHOWN) {
                    let error = crate::format::error_detail(error, i18n);
                    details.push(format!("{} · {error}", short(&shown(path))));
                }
                lines.join(" ").into()
            }
            Banner::Extensions => {
                let rows = self.evaluation.rows.iter().zip(self.paths.iter());
                let rows: Vec<_> = rows
                    .filter(|(row, _)| row.changed && row.extension_changed)
                    .collect();
                for (row, path) in rows.iter().take(SHOWN) {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    details.push(format!("{name} → {}", row.name));
                }
                buttons.push(dismiss(Message::Cancel));
                buttons.push((
                    Message::BatchConfirm,
                    ButtonVariant::Primary,
                    Box::new(|this, window, cx| this.submit(true, window, cx)),
                ));
                counted(Message::BatchExtensions, rows.len())
            }
            Banner::Clear => {
                buttons.push(dismiss(Message::Cancel));
                buttons.push((
                    Message::BatchClear,
                    ButtonVariant::Primary,
                    Box::new(|this, _, cx| this.clear(cx)),
                ));
                counted(Message::BatchClearManual, self.manual.len())
            }
            Banner::Replace(name) => {
                buttons.push((
                    Message::Cancel,
                    ButtonVariant::Secondary,
                    Box::new(|this, window, cx| this.keep_recipe(window, cx)),
                ));
                buttons.push((
                    Message::ConflictReplace,
                    ButtonVariant::Primary,
                    Box::new(|this, window, cx| this.replace_recipe(window, cx)),
                ));
                let mut args = FluentArgs::new();
                args.set("name", name.clone());
                i18n.text_with_args(Message::BatchRecipeExists, &args)
            }
            Banner::Reset(_) => {
                buttons.push((
                    Message::Undo,
                    ButtonVariant::Secondary,
                    Box::new(|this, window, cx| {
                        if let Some(Banner::Reset(composed)) = this.banner.take() {
                            this.undo_reset(*composed, window, cx);
                        }
                    }),
                ));
                buttons.push(dismiss(Message::Close));
                text(Message::BatchWasReset)
            }
            Banner::Failed(report) => {
                if !report.cancelled {
                    let reason = if report.stale {
                        text(Message::BatchStale).to_string()
                    } else {
                        crate::format::error_detail(&report.error, i18n)
                    };
                    details.push(format!("{} · {reason}", short(&report.path)));
                }
                if !report.left.is_empty() {
                    details.push(counted(Message::BatchLeft, report.left.len()).to_string());
                    let left = report.left.iter().take(SHOWN);
                    details
                        .extend(left.map(|(from, to)| format!("{} → {}", short(from), short(to))));
                }
                let copied = report.text();
                if !report.cancelled || !report.left.is_empty() {
                    buttons.push((
                        Message::Copy,
                        ButtonVariant::Secondary,
                        Box::new(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                        }),
                    ));
                }
                buttons.push(dismiss(Message::Close));
                let title = if report.cancelled {
                    Message::BatchStopped
                } else {
                    Message::BatchFailed
                };
                // "No name changed" would contradict the names left changed below.
                let mut title = text(title).to_string();
                if report.restored > 0 || report.left.is_empty() {
                    let restored = counted(Message::BatchRestored, report.restored);
                    title = format!("{title} {restored}");
                }
                if report.unprotected && !report.cancelled {
                    title = format!("{title} {}", text(Message::BatchUnprotectedDetail));
                }
                title.into()
            }
            Banner::Unread(error) => {
                buttons.push(dismiss(Message::Close));
                explained(Message::BatchUnread, error)
            }
            Banner::Unsaved(error) => {
                buttons.push(dismiss(Message::Close));
                explained(Message::BatchUnsaved, error)
            }
        };
        let focus = &self.banner_focus[..buttons.len()];
        let row = div().flex().flex_none().items_center().gap(rems(0.5));
        let mut row = dialog::button_row(row, focus.to_vec());
        for (index, (label, variant, press)) in buttons.into_iter().enumerate() {
            let this = cx.entity().downgrade();
            let button = dialog::button(("batch-banner", index), cx.i18n().text(label), variant);
            row = row.child(button.focus(&focus[index]).on_press(move |window, cx| {
                let _ = this.update(cx, |this, cx| press(this, window, cx));
            }));
        }
        Some(
            div()
                .flex_none()
                .mx(rems(1.0))
                .my(rems(0.75))
                .px(rems(0.75))
                .py(rems(0.5))
                .rounded(rems(0.5))
                .border(rems(0.0625))
                .border_color(theme.warning_border)
                .bg(theme.warning_background)
                .text_color(theme.warning_text)
                .flex()
                .items_center()
                .gap(rems(1.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(rems(0.125))
                        .child(div().child(title))
                        .children(
                            details
                                .into_iter()
                                .map(|line| div().text_size(rems(0.75)).truncate().child(line)),
                        ),
                )
                .child(row),
        )
    }
}
