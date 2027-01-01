use super::*;
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use oxyde_core::models::error::FilesNotGiven;
use std::time::Duration;

mod timing;
pub(in crate::app) use timing::reading_time;

/// `docs/architecture/interface/conventions.md` tells when a card is the right place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Info,
    Success,
    /// Done, but not entirely, or something to do first.
    Warning,
    Error,
}

/// What a card offers besides closing it.
#[derive(Clone)]
enum ToastAction {
    /// Extract the archive the cache could not hold.
    ExtractArchive(String),
    /// Install or download the release the update check found.
    InstallUpdate,
    /// Take back a batch rename, while it is the last action.
    UndoRename(String),
}

pub(crate) struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub message: Message,
    pub detail: String,
    pub count: usize,
    created: std::time::Instant,
    /// How long it shows, by its length.
    time: Duration,
    /// Counts the delays given, the last one alone being followed.
    delays: u32,
    /// Its time is over, but it was held: under the pointer, or not seen yet.
    due: bool,
    hovered: bool,
    action: Option<ToastAction>,
    /// Set while the card fades out before removal.
    leaving: bool,
    /// The main window it comes from (`reporting_window`), which shows it alone
    /// (`shows_report_of`).
    window: Option<WindowId>,
}

impl Toast {
    fn new(kind: ToastKind, message: Message, detail: String, count: usize) -> Self {
        Self {
            id: 0,
            kind,
            message,
            detail,
            count,
            created: std::time::Instant::now(),
            time: Duration::ZERO,
            delays: 0,
            due: false,
            hovered: false,
            action: None,
            leaving: false,
            window: None,
        }
    }

    fn with_action(self, action: Option<ToastAction>) -> Self {
        Self { action, ..self }
    }

    /// Stays until dismissed: an action to take, or a limit or files left to read.
    fn persistent(&self) -> bool {
        matches!(
            self.action,
            Some(ToastAction::ExtractArchive(_) | ToastAction::InstallUpdate)
        ) || self.message == Message::InterruptedOutputClosed
            || oxyde_core::models::error::ArchiveLimitFailure::from_message(&self.detail).is_some()
            || oxyde_core::models::error::ArchiveRecoveryFailure::from_message(&self.detail)
                .is_some()
    }

    fn says(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.message == other.message
            && self.detail == other.detail
            && self.count == other.count
    }

    fn text(&self, i18n: &I18n) -> SharedString {
        let mut args = FluentArgs::new();
        args.set(
            "detail",
            if matches!(self.kind, ToastKind::Warning | ToastKind::Error) {
                crate::format::error_detail(&self.detail, i18n)
            } else {
                crate::format::display_paths(&self.detail)
            },
        );
        args.set("count", self.count);
        args.set(
            "number",
            crate::format::format_number(self.count as u64, i18n.language()),
        );
        i18n.text_with_args(self.message, &args)
    }
}

/// Exit fade, shorter than the entrance so dismissal feels immediate.
const TOAST_EXIT: Duration = Duration::from_millis(100);
const TOAST_ENTER: Duration = Duration::from_millis(140);

impl OxydeApp {
    /// Shows the kept files in the views; the caller reports them.
    pub(crate) fn refresh_after_archive_recovery(
        &mut self,
        detail: &str,
        cx: &mut Context<Self>,
    ) -> Option<oxyde_core::models::error::ArchiveRecoveryFailure> {
        let recovery = oxyde_core::models::error::ArchiveRecoveryFailure::from_message(detail)?;
        self.refresh_all_tabs(cx);
        self.refresh_sidebars();
        self.reconcile_watchers(cx);
        Some(recovery)
    }

    /// Reports the files an action in an archive kept, None being `detail`'s: false then.
    pub(crate) fn archive_recovery_notice(&mut self, detail: &str, cx: &mut Context<Self>) -> bool {
        if self.refresh_after_archive_recovery(detail, cx).is_none() {
            return false;
        }
        self.report_notice((Message::ArchiveRecoveryNotice, detail.into()), None);
        cx.notify();
        true
    }

    pub(crate) fn change_pinned(&mut self, path: String, remove: bool, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                if remove {
                    oxyde_fs::commands::system::remove_from_quick_access(path)
                } else {
                    oxyde_fs::commands::system::add_to_quick_access(path)
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(())) => this.refresh_quick_access(cx),
                    Ok(Err(error)) => this.toast(
                        ToastKind::Error,
                        Message::ToastFailed,
                        error.to_string(),
                        0,
                        cx,
                    ),
                    Err(error) => this.toast(
                        ToastKind::Error,
                        Message::ToastFailed,
                        error.to_string(),
                        0,
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn toast(
        &mut self,
        kind: ToastKind,
        message: Message,
        detail: String,
        count: usize,
        cx: &mut Context<Self>,
    ) {
        self.show_toast(Toast::new(kind, message, detail, count), cx);
    }

    fn show_toast(&mut self, mut toast: Toast, cx: &mut Context<Self>) {
        toast.window = match toast.action {
            // Oxyde's own news, in the active browsing window.
            Some(ToastAction::InstallUpdate) => None,
            _ => self.reporting_window(),
        };
        // The same refusal again: its card starts over rather than showing twice.
        let shown = self.toasts.iter().find(|shown| {
            let again = shown.kind != ToastKind::Success
                && shown.action.is_none()
                && toast.action.is_none()
                && shown.window == toast.window
                && !shown.leaving;
            shown.says(&toast) && (again || shown.created.elapsed().as_secs_f32() < 1.0)
        });
        if let Some((id, time)) = shown.map(|shown| (shown.id, shown.time)) {
            self.expire_toast_in(id, time, cx);
            return;
        }
        self.next_toast_id += 1;
        let id = self.next_toast_id;
        let time = reading_time(&toast.text(cx.i18n())).max(toast.kind.shown_at_least());
        toast.id = id;
        toast.time = time;
        self.toasts.push(toast);
        self.limit_toasts();
        cx.notify();
        self.expire_toast_in(id, time, cx);
    }

    pub(crate) fn archive_cache_failed(
        &mut self,
        issue: oxyde_core::models::error::ArchiveCacheIssue,
        source: String,
        cx: &mut Context<Self>,
    ) {
        use oxyde_core::models::error::ArchiveCacheIssue;
        let message = match issue {
            ArchiveCacheIssue::Full => Message::ArchiveCacheFull,
            ArchiveCacheIssue::Busy => Message::ArchiveCacheBusy,
            ArchiveCacheIssue::Unavailable => Message::ArchiveCacheUnavailable,
        };
        let name = std::path::Path::new(&source)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let toast = Toast::new(ToastKind::Error, message, name, 0);
        let action = ToastAction::ExtractArchive(source);
        self.show_toast(toast.with_action(Some(action)), cx);
    }

    /// Reports a batch rename and offers to undo it.
    pub(super) fn batch_renamed(&mut self, count: usize, cx: &mut Context<Self>) {
        let toast = Toast::new(ToastKind::Success, Message::BatchDone, String::new(), count);
        let action = self.history.next_undo().map(ToastAction::UndoRename);
        self.show_toast(toast.with_action(action), cx);
    }

    /// Offers the update until it is installed, downloaded or dismissed.
    pub(super) fn announce_update(&mut self, version: String, cx: &mut Context<Self>) {
        self.dismiss_update_announcement(cx);
        let toast = Toast::new(
            ToastKind::Success,
            Message::UpdateAvailableToast,
            version,
            0,
        );
        self.show_toast(toast.with_action(Some(ToastAction::InstallUpdate)), cx);
    }

    pub(super) fn dismiss_update_announcement(&mut self, cx: &mut Context<Self>) {
        let announced: Vec<u64> = self
            .toasts
            .iter()
            .filter(|toast| matches!(toast.action, Some(ToastAction::InstallUpdate)))
            .map(|toast| toast.id)
            .collect();
        for id in announced {
            self.dismiss_toast(id, cx);
        }
    }

    fn extract_archive_to_folder(&mut self, source: String, toast_id: u64, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(cx.i18n().text(Message::ArchiveCacheExtract)),
        });
        cx.spawn(async move |this, cx| {
            let folder = match prompt.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => path,
                    None => return,
                },
                Ok(Ok(None)) => return,
                result => {
                    let detail = format!("{result:?}");
                    let _ = this.update(cx, |this, cx| {
                        this.toast(ToastKind::Error, Message::OpenItemFailed, detail, 0, cx)
                    });
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.toasts.retain(|toast| toast.id != toast_id);
                cx.notify();
            });
            let result = tokio::task::spawn_blocking(move || {
                let exported = oxyde_archive::commands::archive::extract_archive_file_to(
                    std::path::Path::new(&source),
                    &folder,
                )?;
                let path = exported.path.to_string_lossy();
                let opened = crate::platform::platform().open_item(&path);
                Ok::<_, oxyde_core::models::CommandError>((exported, opened))
            })
            .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Ok((exported, opened))) => {
                    this.toast(
                        ToastKind::Success,
                        Message::ArchiveCacheExported,
                        exported.path.to_string_lossy().into_owned(),
                        0,
                        cx,
                    );
                    if exported.unverified {
                        let told = FilesNotGiven::only_unverified(1).to_string();
                        this.report_notice((Message::TransferFailed, told), None);
                    }
                    if let Err(error) = opened {
                        this.toast(ToastKind::Error, Message::OpenItemFailed, error, 0, cx);
                    }
                }
                Ok(Err(error)) => this.toast(
                    ToastKind::Error,
                    Message::OpenItemFailed,
                    error.to_string(),
                    0,
                    cx,
                ),
                Err(error) => this.toast(
                    ToastKind::Error,
                    Message::OpenItemFailed,
                    error.to_string(),
                    0,
                    cx,
                ),
            });
        })
        .detach();
    }

    /// Fades a card out, then removes it.
    fn dismiss_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(toast) = self
            .toasts
            .iter_mut()
            .find(|toast| toast.id == id && !toast.leaving)
        else {
            return;
        };
        toast.leaving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_EXIT).await;
            let _ = this.update(cx, |this, cx| {
                this.toasts.retain(|toast| toast.id != id);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn render_toasts(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *cx.theme();
        let handle = cx.entity();
        // Each window shows its own cards. A file chooser shows no progress: the
        // operations window shows that of the operations started there.
        let mut cards = if self.chooser.is_some() {
            Vec::new()
        } else {
            crate::components::operations::render_operation_progress(self, window, cx)
        };
        let mut stack_width = 24.0_f32;
        let shown = self
            .toasts
            .iter()
            .filter(|toast| self.shows_report_of(toast.window));
        cards.extend(shown.map(|toast| {
            let id = toast.id;
            let close = handle.clone();
            let act = handle.clone();
            let hover = handle.clone();
            let action = toast.action.clone();
            let (icon, color) = match toast.kind {
                ToastKind::Info => ("icons/info.svg", theme.accent),
                ToastKind::Success => ("icons/circle-check.svg", theme.toast_success),
                ToastKind::Warning => ("icons/triangle-exclamation-point.svg", theme.warning_text),
                ToastKind::Error => ("icons/circle-x.svg", theme.toast_error),
            };
            let message = toast.text(cx.i18n());
            let leaving = toast.leaving;
            let width = if matches!(action, Some(ToastAction::ExtractArchive(_)))
                || message.chars().count() > 120
            {
                40.0
            } else {
                24.0
            };
            stack_width = stack_width.max(width);
            div()
                .id(("toast", id))
                .flex_none()
                .max_w(
                    rem_pixels(rems(width)).min(
                        (crate::components::client_decorations::content_bounds(window)
                            .size
                            .width
                            - rem_pixels(rems(2.25)))
                        .max(px(1.0)),
                    ),
                )
                .px(rems(1.0))
                .py(rems(0.75))
                .rounded(rems(0.5))
                .border(rems(0.0625))
                .border_color(theme.border)
                .bg(theme.surface)
                .shadow(crate::style::rem_shadow(false))
                .occlude()
                .on_hover(move |hovered, _, cx| {
                    hover.update(cx, |this, cx| this.toast_hovered(id, *hovered, cx));
                })
                .flex()
                .items_center()
                .gap(rems(0.75))
                .text_size(rems(0.8125))
                .text_color(theme.text)
                .child(
                    svg()
                        .path(icon)
                        .size(rems(1.125))
                        .flex_shrink_0()
                        .text_color(color),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(rems(0.5))
                        .child(crate::format::breakable_paths(message))
                        .when_some(action, |column, action| match action {
                            ToastAction::ExtractArchive(source) => column.child(
                                toast_button(
                                    ("archive-cache-export", id),
                                    cx.i18n().text(Message::ArchiveCacheExtract),
                                    theme,
                                )
                                .on_click(move |_, _, cx| {
                                    act.update(cx, |this, cx| {
                                        this.extract_archive_to_folder(source.clone(), id, cx)
                                    });
                                }),
                            ),
                            ToastAction::UndoRename(batch) => {
                                let last = self.history.next_undo() == Some(batch);
                                column.when(last && !self.history_operation_in_progress, |column| {
                                    column.child(
                                        toast_button(
                                            ("batch-rename-undo", id),
                                            cx.i18n().text(Message::BatchUndo),
                                            theme,
                                        )
                                        .on_click(
                                            move |_, _, cx| {
                                                act.update(cx, |this, cx| {
                                                    this.dismiss_toast(id, cx);
                                                    this.execute_undo(cx);
                                                });
                                            },
                                        ),
                                    )
                                })
                            }
                            ToastAction::InstallUpdate => match self.update_status {
                                UpdateStatus::Available(_) => column.child(
                                    toast_button(
                                        ("update-install", id),
                                        cx.i18n().text(if updates_by_hand() {
                                            Message::UpdateToastDownload
                                        } else {
                                            Message::UpdateToastInstall
                                        }),
                                        theme,
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            act.update(cx, |this, cx| this.install_update(cx));
                                        },
                                    ),
                                ),
                                UpdateStatus::Downloading => column.child(
                                    div()
                                        .text_color(theme.text_muted)
                                        .child(cx.i18n().text(Message::UpdateDownloading)),
                                ),
                                _ => column,
                            },
                        }),
                )
                .child(
                    div()
                        .id(("toast-close", id))
                        .ml_auto()
                        .self_start()
                        .p(rems(0.25))
                        .rounded(rems(0.25))
                        .flex_shrink_0()
                        .hover(|style| style.bg(theme.hover))
                        .on_click(move |_, _, cx| {
                            close.update(cx, |this, cx| this.dismiss_toast(id, cx));
                        })
                        .child(
                            svg()
                                .path("icons/x.svg")
                                .size(rems(0.875))
                                .text_color(theme.text),
                        ),
                )
                .relative()
                .map(|card| {
                    let shift = window.rem_size() * 0.5;
                    if leaving {
                        card.with_animation(
                            SharedString::from(format!("toast-exit-{id}")),
                            Animation::new(TOAST_EXIT).with_easing(ease_out_quint()),
                            |card, delta| card.opacity(1.0 - delta),
                        )
                        .into_any_element()
                    } else {
                        card.with_animation(
                            SharedString::from(format!("toast-enter-{id}")),
                            Animation::new(TOAST_ENTER).with_easing(ease_out_quint()),
                            move |card, delta| card.left(shift * (1.0 - delta)).opacity(delta),
                        )
                        .into_any_element()
                    }
                })
        }));
        if cards.is_empty() {
            return div();
        }
        let maximum_height = notification_height(
            crate::components::client_decorations::content_bounds(window)
                .size
                .height,
            window.rem_size(),
        );
        div()
            .absolute()
            .bottom(crate::style::STATUS_BAR_HEIGHT)
            .right_0()
            .child(crate::components::scroll_area::scroll_area(
                "notification-stack-scroll-state",
                div()
                    .max_w(
                        rem_pixels(rems(stack_width + 1.75)).min(
                            (crate::components::client_decorations::content_bounds(window)
                                .size
                                .width
                                - rem_pixels(rems(0.5)))
                            .max(px(0.0)),
                        ),
                    )
                    .max_h(maximum_height),
                div()
                    .id("notification-stack-scroll")
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(rems(0.5))
                    .p(rems(0.5))
                    .children(cards),
                false,
                window,
                cx,
            ))
    }
}

/// The accent button under a card's message.
fn toast_button(
    id: impl Into<ElementId>,
    label: SharedString,
    theme: crate::theme::OxydeTheme,
) -> Stateful<Div> {
    div()
        .id(id)
        .self_start()
        .px(rems(0.75))
        .py(rems(0.375))
        .rounded(rems(0.25))
        .border(rems(0.0625))
        .border_color(theme.accent)
        .bg(theme.accent)
        .text_color(theme.text_on_accent)
        .hover(|style| style.opacity(0.9))
        .child(label)
}

fn notification_height(viewport: Pixels, rem: Pixels) -> Pixels {
    (viewport
        - (crate::style::STATUS_BAR_HEIGHT + crate::components::title_bar::TITLEBAR_H + rems(1.5))
            .to_pixels(rem))
    .max(px(0.0))
}

#[cfg(test)]
#[path = "toasts/tests/geometry.rs"]
mod tests;
