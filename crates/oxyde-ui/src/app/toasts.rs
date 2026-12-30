use super::*;
use crate::i18n::{FluentArgs, I18nContext, Message};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Info,
    Success,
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
    action: Option<ToastAction>,
    /// Set while the card fades out before removal.
    leaving: bool,
    /// The main window it comes from (`reporting_window`), which shows it alone
    /// (`shows_report_of`).
    window: Option<WindowId>,
}

impl Toast {
    /// Stays until dismissed: an action to take, or a limit or recovery to read.
    fn persistent(&self) -> bool {
        matches!(
            self.action,
            Some(ToastAction::ExtractArchive(_) | ToastAction::InstallUpdate)
        ) || oxyde_core::models::error::ArchiveLimitFailure::from_message(&self.detail).is_some()
            || oxyde_core::models::error::ArchiveRecoveryFailure::from_message(&self.detail)
                .is_some()
    }
}

/// Exit fade, shorter than the entrance so dismissal feels immediate.
const TOAST_EXIT: std::time::Duration = std::time::Duration::from_millis(100);
const TOAST_ENTER: std::time::Duration = std::time::Duration::from_millis(140);

impl OxydeApp {
    /// Shows the kept files in the views; the caller chooses how to report them.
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

    pub(crate) fn archive_recovery_notice(&mut self, detail: &str, cx: &mut Context<Self>) -> bool {
        let Some(recovery) = self.refresh_after_archive_recovery(detail, cx) else {
            return false;
        };
        self.toast(
            if recovery.completed {
                ToastKind::Info
            } else {
                ToastKind::Error
            },
            Message::ArchiveRecoveryNotice,
            detail.into(),
            0,
            cx,
        );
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
        if self.toasts.last().is_some_and(|toast| {
            toast.kind == kind
                && toast.message == message
                && toast.detail == detail
                && toast.count == count
                && toast.created.elapsed().as_secs_f32() < 1.0
        }) {
            return;
        }
        self.next_toast_id += 1;
        let id = self.next_toast_id;
        self.toasts.push(Toast {
            id,
            kind,
            message,
            detail,
            count,
            created: std::time::Instant::now(),
            action: None,
            leaving: false,
            window: self.reporting_window(),
        });
        // Bound the overlay when many independent actions finish together.
        // A toast that waits to be read (archive recovery or limit) goes last.
        if self.toasts.len() > 5 {
            let oldest = self
                .toasts
                .iter()
                .position(|toast| !toast.persistent())
                .unwrap_or(0);
            self.toasts.remove(oldest);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(if kind == ToastKind::Info {
                    2
                } else {
                    5
                }))
                .await;
            let _ = this.update(cx, |this, cx| {
                let expires = this
                    .toasts
                    .iter()
                    .any(|toast| toast.id == id && !toast.persistent());
                if expires {
                    this.dismiss_toast(id, cx);
                }
            });
        })
        .detach();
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
        self.toast(ToastKind::Error, message, name, 0, cx);
        if let Some(toast) = self.toasts.last_mut() {
            toast.action = Some(ToastAction::ExtractArchive(source));
        }
    }

    /// Reports a batch rename and offers to undo it.
    pub(super) fn batch_renamed(&mut self, count: usize, cx: &mut Context<Self>) {
        self.toast(
            ToastKind::Success,
            Message::BatchDone,
            String::new(),
            count,
            cx,
        );
        if let Some(toast) = self.toasts.last_mut() {
            toast.action = self.history.next_undo().map(ToastAction::UndoRename);
        }
    }

    /// Offers the update until it is installed, downloaded or dismissed.
    pub(super) fn announce_update(&mut self, version: String, cx: &mut Context<Self>) {
        self.dismiss_update_announcement(cx);
        self.toast(
            ToastKind::Success,
            Message::UpdateAvailableToast,
            version,
            0,
            cx,
        );
        // Oxyde's own news, in the active browsing window.
        if let Some(toast) = self.toasts.last_mut() {
            toast.action = Some(ToastAction::InstallUpdate);
            toast.window = None;
        }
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
                let path = oxyde_archive::commands::archive::extract_archive_file_to(
                    std::path::Path::new(&source),
                    &folder,
                )?;
                let opened = crate::platform::platform().open_item(&path.to_string_lossy());
                Ok::<_, oxyde_core::models::CommandError>((path, opened))
            })
            .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Ok((path, opened))) => {
                    this.toast(
                        ToastKind::Success,
                        Message::ArchiveCacheExported,
                        path.to_string_lossy().into_owned(),
                        0,
                        cx,
                    );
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
            let action = toast.action.clone();
            let mut args = FluentArgs::new();
            args.set(
                "detail",
                if toast.kind == ToastKind::Error
                    || oxyde_core::models::error::ArchiveRecoveryFailure::from_message(
                        &toast.detail,
                    )
                    .is_some()
                {
                    crate::format::error_detail(&toast.detail, cx.i18n())
                } else {
                    crate::format::display_paths(&toast.detail)
                },
            );
            args.set("count", toast.count);
            args.set(
                "number",
                crate::format::format_number(toast.count as u64, cx.i18n().language()),
            );
            let (icon, color) = match toast.kind {
                ToastKind::Info => ("icons/info.svg", theme.accent),
                ToastKind::Success => ("icons/circle-check.svg", theme.toast_success),
                ToastKind::Error => ("icons/circle-x.svg", theme.toast_error),
            };
            let message = cx.i18n().text_with_args(toast.message, &args);
            let leaving = toast.leaving;
            let width = if matches!(action, Some(ToastAction::ExtractArchive(_)))
                || toast.message == Message::ArchiveRecoveryNotice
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
                        .when(toast.message == Message::ArchiveRecoveryNotice, |column| {
                            let detail = crate::format::error_detail(&toast.detail, cx.i18n());
                            column.child(crate::format::breakable_paths(detail))
                        })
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
