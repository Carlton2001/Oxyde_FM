//! Operation notices: a heading, the cause set apart, then what to do next.
use crate::app::file_operations::RetriedWork;
use crate::app::trash_settings::Unrestored;
use crate::app::OxydeApp;
use crate::components::confirmation::{self, panel, Tone};
use crate::components::dialog;
use crate::components::modal::Modal;
use crate::components::scroll_area::scroll_area;
use crate::elements::button::ButtonVariant;
use crate::format::{breakable_paths, display_paths, error_detail, format_number};
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;
use oxyde_core::models::error::{
    ArchiveRecoveryFailure, DeleteBatchFailure, FilesNotGiven, MountNotEntered, NotEnoughSpace,
};

impl OxydeApp {
    /// Closes the notice shown; the next one queued takes its place.
    pub(crate) fn dismiss_notice(&mut self) {
        let next = self.queued_notices.pop_front();
        self.notice_retry = next.as_ref().and_then(|(_, retry, _)| retry.clone());
        self.notice_window = next.as_ref().and_then(|(_, _, window)| *window);
        self.file_operation_notice = next.map(|(notice, _, _)| notice);
    }
}

/// The parts of a notice, filled per failure kind and laid out the same way.
struct Notice {
    title: SharedString,
    heading: SharedString,
    note: Option<SharedString>,
    cause: Option<String>,
    /// Paths, each with why it is listed when they do not share the cause.
    locations: Vec<(String, Option<String>)>,
    locations_label: Message,
    more: Option<SharedString>,
    hint: Option<SharedString>,
}

/// Files named by a refused deletion, the others being counted.
const SHOWN_LAST_COPIES: usize = 5;

/// A longer list scrolls in its panel.
const UNSCROLLED_LOCATIONS: usize = 8;

/// How many of the `count` items left are not among the `names` listed.
fn unlisted(count: usize, names: &[String], i18n: &I18n) -> Option<SharedString> {
    let omitted = count.saturating_sub(names.len());
    (omitted > 0).then(|| {
        let mut args = FluentArgs::new();
        args.set("count", omitted);
        args.set("number", format_number(omitted as u64, i18n.language()));
        i18n.text_with_args(Message::DuplicateLastCopyMore, &args)
    })
}

fn listed(names: &[String]) -> Vec<(String, Option<String>)> {
    names
        .iter()
        .map(|name| (oxyde_core::utils::path_text::display(name), None))
        .collect()
}

/// A transfer that went on without what a phone or a camera did not give, without what the
/// user skipped, or without the links of an archive that cannot be created. Also one that
/// took all of them from a damaged archive.
fn files_left(left: FilesNotGiven, retry: bool, i18n: &I18n) -> Notice {
    let (heading, cause) = crate::format::files_not_given(&left, i18n);
    if left.failed == 0 {
        return Notice {
            title: i18n.text(Message::ArchiveUnverifiedTitle),
            heading,
            note: None,
            cause: Some(cause),
            locations: Vec::new(),
            locations_label: Message::ArchiveLeftList,
            more: None,
            hint: None,
        };
    }
    let (title, others, list) = if !left.archived.is_empty() {
        (
            Message::ArchiveLeftTitle,
            Message::ArchiveLeftOthers,
            Message::ArchiveLeftList,
        )
    } else {
        (
            Message::FilesNotGivenTitle,
            Message::FilesNotGivenOthers,
            if left.skipped {
                Message::ItemsSkippedList
            } else {
                Message::FilesNotGivenList
            },
        )
    };
    Notice {
        title: i18n.text(title),
        heading,
        note: (left.failed < left.total).then(|| i18n.text(others)),
        cause: Some(cause),
        locations: listed(&left.names),
        locations_label: list,
        more: unlisted(left.failed, &left.names, i18n),
        hint: retry.then(|| {
            i18n.text(if left.skipped {
                Message::ItemsSkippedHint
            } else {
                asked_again(&left.first)
            })
        }),
    }
}

/// What Retry asks of a phone or a camera that did not give every file.
fn asked_again(cause: &str) -> Message {
    // The originals have other names than the photos the device converted.
    if cause.contains(oxyde_core::models::error::DEVICE_CONVERSION) {
        Message::FilesNotGivenOriginalsHint
    } else if NotEnoughSpace::from_message(cause).is_some() {
        Message::SpaceHint
    } else {
        Message::FilesNotGivenHint
    }
}

/// Whether closing the programs that use an item may let it be deleted. Windows also denies the
/// access to a program that runs; elsewhere, only the rights are missing.
fn closing_helps(cause: &str) -> bool {
    use oxyde_core::models::error::DeleteAccessDenied;
    cfg!(target_os = "windows") || !DeleteAccessDenied::from_message(cause)
}

/// A deletion refused because it would leave no copy: `detail` lists a file per line.
fn last_copy(detail: &str, i18n: &I18n) -> Notice {
    use oxyde_core::utils::path_text::display;
    let paths: Vec<&str> = detail.lines().collect();
    let counted = |count: usize| {
        let mut args = FluentArgs::new();
        args.set("count", count);
        args.set("number", format_number(count as u64, i18n.language()));
        args
    };
    let mut args = counted(paths.len());
    args.set(
        "name",
        paths
            .first()
            .and_then(|path| std::path::Path::new(path).file_name())
            .map(|name| display(&name.to_string_lossy()))
            .unwrap_or_default(),
    );
    let omitted = paths.len().saturating_sub(SHOWN_LAST_COPIES);
    Notice {
        title: i18n.text(Message::DuplicateLastCopyTitle),
        heading: i18n.text_with_args(Message::DuplicateLastCopy, &args),
        note: None,
        cause: None,
        locations: paths
            .iter()
            .take(SHOWN_LAST_COPIES)
            .map(|path| (display(path), None))
            .collect(),
        locations_label: Message::DuplicateLastCopyFiles,
        more: (omitted > 0)
            .then(|| i18n.text_with_args(Message::DuplicateLastCopyMore, &counted(omitted))),
        hint: Some(i18n.text_with_args(Message::DuplicateLastCopyHint, &args)),
    }
}

/// What an Undo, a Redo or a restoration left for the user to look at: `detail` lists a path
/// per line.
fn left_to_check(key: Message, detail: &str, i18n: &I18n) -> Option<Notice> {
    let (title, label, hint) = match key {
        Message::UndoRecoveryIncomplete => (
            Message::UndoIncompleteTitle,
            Message::ArchiveRecoveryLocations,
            Message::ArchiveRecoveryStoppedHint,
        ),
        Message::RedoMoveIncomplete => (
            Message::RedoIncompleteTitle,
            Message::ArchiveRecoveryLocations,
            Message::ArchiveRecoveryStoppedHint,
        ),
        Message::UndoStagedOutputRetained => (
            Message::UndoIncompleteTitle,
            Message::ItemsToCheckList,
            Message::UndoStagedOutputHint,
        ),
        Message::UndoLeftInTrash => (
            Message::UndoIncompleteTitle,
            Message::ItemsToCheckList,
            Message::UndoLeftInTrashHint,
        ),
        Message::RestoreRightsLeft => (
            Message::RestoreIncompleteTitle,
            Message::ItemsToCheckList,
            Message::RestoreRightsLeftHint,
        ),
        _ => return None,
    };
    Some(Notice {
        title: i18n.text(title),
        heading: i18n.text(key),
        note: None,
        cause: None,
        locations: detail
            .lines()
            .map(|path| {
                let path = display_paths(path);
                (oxyde_core::utils::path_text::display(&path), None)
            })
            .collect(),
        locations_label: label,
        more: None,
        hint: Some(i18n.text(hint)),
    })
}

fn unrestored(left: Unrestored, i18n: &I18n) -> Notice {
    let number = |count: usize| format_number(count as u64, i18n.language());
    let heading = if left.stopped {
        let mut args = FluentArgs::new();
        args.set("restored", left.restored);
        args.set("number", number(left.restored));
        args.set("left", left.failed);
        args.set("left_number", number(left.failed));
        i18n.text_with_args(Message::TrashRestoreStopped, &args)
    } else if left.restored == 0 && left.failed == 1 {
        i18n.text(Message::TrashRestoreSingleFailed)
    } else {
        let mut args = FluentArgs::new();
        args.set("restored", left.restored);
        args.set("number", number(left.restored));
        args.set("failed", left.failed);
        args.set("failed_number", number(left.failed));
        i18n.text_with_args(Message::TrashRestoreSummary, &args)
    };
    let names: Vec<String> = left.items.iter().map(|(path, _)| path.clone()).collect();
    let mut locations = listed(&names);
    let causes: Vec<String> = left
        .items
        .iter()
        .map(|(_, cause)| error_detail(cause, i18n))
        .collect();
    // Stopped, the first cause is that of the stop, whatever the others.
    let shared = causes.iter().all(|cause| *cause == causes[0]);
    let cause = if shared || left.stopped {
        causes.into_iter().next()
    } else {
        for (location, cause) in locations.iter_mut().zip(causes) {
            location.1 = Some(cause);
        }
        None
    };
    Notice {
        title: i18n.text(Message::RestoreIncompleteTitle),
        heading,
        note: None,
        cause,
        locations,
        locations_label: Message::TrashRestoreLeftList,
        more: unlisted(left.failed, &names, i18n),
        hint: None,
    }
}

/// The notice shown as plain text, for a window that could not open.
pub(in crate::app::dialog_windows) fn notice_text(app: &OxydeApp, i18n: &I18n) -> Option<String> {
    let (key, detail) = app.file_operation_notice.as_ref()?;
    let notice = notice(*key, detail, None, i18n);
    let mut lines = vec![notice.heading.to_string()];
    lines.extend(notice.locations.into_iter().map(|(path, _)| path));
    lines.extend(notice.cause);
    lines.extend(notice.hint.map(|hint| hint.to_string()));
    Some(lines.join("\n"))
}

fn notice(key: Message, detail: &str, retry: Option<&RetriedWork>, i18n: &I18n) -> Notice {
    if key == Message::DuplicateLastCopy {
        return last_copy(detail, i18n);
    }
    if key == Message::TrashRestoreSummary {
        if let Some(left) = Unrestored::from_detail(detail) {
            return unrestored(left, i18n);
        }
    }
    if let Some(left) = left_to_check(key, detail, i18n) {
        return left;
    }
    if let Some(left) = FilesNotGiven::from_message(detail) {
        let mut notice = files_left(left, retry.is_some(), i18n);
        // Some files listed, but none of them given: the drag was all or nothing.
        if key == Message::DragExportFailed {
            notice.note = Some(i18n.text(Message::DragExportFailed));
        }
        return notice;
    }
    if let Some((failure, _)) =
        oxyde_platform_api::commands::volume_format::FormatFailure::from_message(detail)
    {
        return Notice {
            title: i18n.text(Message::FormatFailedTitle),
            heading: i18n.text(Message::FormatFailedHeading),
            note: None,
            cause: Some(crate::format::format_failure(&failure, i18n)),
            locations: Vec::new(),
            locations_label: Message::ArchiveRecoveryLocations,
            more: None,
            hint: Some(i18n.text(Message::FormatFailedHint)),
        };
    }
    if let Some(recovery) = ArchiveRecoveryFailure::from_message(detail) {
        let more = (recovery.omitted > 0).then(|| {
            let mut args = FluentArgs::new();
            args.set("count", format_number(recovery.omitted, i18n.language()));
            i18n.text_with_args(Message::ArchiveRecoveryMore, &args)
        });
        let cause = crate::format::recovery_cause_is_explained(&recovery.cause)
            .then(|| error_detail(&recovery.cause, i18n));
        let (heading, hint) = if recovery.completed {
            (
                Message::ArchiveRecoveryCompletedHeading,
                Message::ArchiveRecoveryCompletedHint,
            )
        } else {
            (
                Message::ArchiveRecoveryStoppedHeading,
                Message::ArchiveRecoveryStoppedHint,
            )
        };
        return Notice {
            title: i18n.text(Message::ArchiveRecoveryNotice),
            heading: i18n.text(heading),
            note: None,
            cause,
            locations: recovery
                .locations
                .iter()
                .map(|path| (display_paths(path), None))
                .collect(),
            locations_label: Message::ArchiveRecoveryLocations,
            more,
            hint: Some(i18n.text(hint)),
        };
    }
    let batch = DeleteBatchFailure::from_message(detail);
    // Only a deletion stops at a mount; retrying would not get past it.
    let deletion = matches!(retry, Some(RetriedWork::Deletion { .. }));
    if batch.is_some() || deletion || MountNotEntered::from_message(detail).is_some() {
        let (heading, note, cause) = match &batch {
            Some(batch) => (
                crate::format::items_not_deleted(batch, i18n),
                batch
                    .total
                    .map_or(!batch.unfinished, |total| batch.failed < total)
                    .then(|| i18n.text(Message::DeleteBatchProcessed)),
                batch.first.as_str(),
            ),
            None => (i18n.text(Message::DeleteSingleFailed), None, detail),
        };
        let left = batch.as_ref().map_or(&[][..], |batch| &batch.names);
        return Notice {
            title: i18n.text(Message::DeleteFailedTitle),
            heading,
            note,
            cause: Some(error_detail(cause, i18n)),
            locations: listed(left),
            locations_label: Message::DeleteLeftList,
            more: batch
                .as_ref()
                .and_then(|batch| unlisted(batch.failed, left, i18n)),
            hint: (deletion && closing_helps(cause)).then(|| i18n.text(Message::DeleteRetryHint)),
        };
    }
    let (title, heading) = match key {
        Message::DragExportFailed => (Message::TransferFailedTitle, Message::DragExportFailed),
        _ => (Message::TransferFailedTitle, Message::TransferFailedHeading),
    };
    Notice {
        title: i18n.text(title),
        heading: i18n.text(heading),
        note: None,
        cause: (!detail.trim().is_empty()).then(|| error_detail(detail, i18n)),
        locations: Vec::new(),
        locations_label: Message::ArchiveRecoveryLocations,
        more: None,
        hint: retry.map(|_| i18n.text(asked_again(detail))),
    }
}

fn paragraphs(
    notice: Notice,
    cause_color: Hsla,
    theme: OxydeTheme,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> Vec<AnyElement> {
    let mut paragraphs = vec![div()
        .font_weight(FontWeight::MEDIUM)
        .child(breakable_paths(notice.heading))
        .into_any_element()];
    if let Some(note) = notice.note {
        paragraphs.push(confirmation::detail(note, theme));
    }
    if !notice.locations.is_empty() {
        let label = cx.i18n().text(notice.locations_label);
        let mut list = panel(theme, theme.text_muted, label);
        let scrolled = notice.locations.len() > UNSCROLLED_LOCATIONS;
        let locations = notice.locations.into_iter().map(|(location, cause)| {
            div()
                .child(breakable_paths(location))
                .when_some(cause, |item, cause| {
                    item.child(div().text_color(cause_color).child(breakable_paths(cause)))
                })
        });
        list = if scrolled {
            list.child(scroll_area(
                "operation-notice-locations",
                div().max_h(rems(10.0)),
                div()
                    .id("operation-notice-locations")
                    .flex()
                    .flex_col()
                    .gap(rems(0.25))
                    .children(locations),
                false,
                window,
                cx,
            ))
        } else {
            list.children(locations)
        };
        if let Some(more) = notice.more {
            list = list.child(
                div()
                    .text_size(rems(0.75))
                    .text_color(theme.text_muted)
                    .child(more),
            );
        }
        paragraphs.push(list.into_any_element());
    }
    if let Some(cause) = notice.cause {
        paragraphs.push(
            panel(
                theme,
                cause_color,
                cx.i18n().text(Message::DeleteFailureCause),
            )
            .child(div().text_color(cause_color).child(breakable_paths(cause)))
            .into_any_element(),
        );
    }
    if let Some(hint) = notice.hint {
        paragraphs.push(
            div()
                .mt(rems(0.5))
                .child(confirmation::detail(hint, theme))
                .into_any_element(),
        );
    }
    paragraphs
}

pub(super) fn render_notice(
    app: &OxydeApp,
    owner: Entity<OxydeApp>,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let Some((key, detail)) = app.file_operation_notice.clone() else {
        return div();
    };
    let retry = app
        .notice_retry
        .as_ref()
        .filter(|retry| retry.detail == detail)
        .map(|retry| &retry.work);
    let theme = *cx.theme();
    let notice = notice(key, &detail, retry, cx.i18n());
    let retry = retry.is_some();
    let title = notice.title.clone();
    let left = FilesNotGiven::from_message(&detail);
    // Links left out by design are told, not blamed on a failure.
    let archived = left.as_ref().is_some_and(|left| !left.archived.is_empty());
    let unverified = left.as_ref().is_some_and(|left| left.unverified);
    let cause_color = if archived || unverified {
        theme.text
    } else {
        theme.error
    };
    // A refusal destroyed nothing and failed nothing; the user chose what to skip.
    let (icon, tone) = if key == Message::DuplicateLastCopy {
        ("icons/files.svg", Tone::Neutral)
    } else if unverified {
        ("icons/triangle-exclamation-point.svg", Tone::Neutral)
    } else if archived || left.is_some_and(|left| left.skipped) {
        ("icons/info.svg", Tone::Neutral)
    // Done, with something left to look at.
    } else if matches!(
        key,
        Message::UndoStagedOutputRetained | Message::UndoLeftInTrash | Message::RestoreRightsLeft
    ) {
        ("icons/triangle-exclamation-point.svg", Tone::Neutral)
    } else {
        ("icons/circle-x.svg", Tone::Danger)
    };
    let paragraphs = paragraphs(notice, cause_color, theme, window, cx);
    let keyboard = owner.clone();
    let close = owner.clone();
    let button = owner.clone();
    let retry_button = owner;
    let dismiss = |handle: &Entity<OxydeApp>, cx: &mut App| {
        handle.update(cx, |app, cx| {
            app.dismiss_notice();
            cx.notify();
        });
    };
    // Close holds the dialog window's own focus, the first it gets.
    let retry_focus = window
        .use_keyed_state("operation-notice-retry", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let order: Vec<FocusHandle> = if retry {
        vec![focus.clone(), retry_focus.clone()]
    } else {
        vec![focus.clone()]
    };
    let modal = Modal::new(
        "operation-notice",
        title,
        confirmation::body(icon, tone, SharedString::default(), paragraphs, None, theme),
    )
    .title_icon(icon)
    .on_close(move |_, cx| dismiss(&close, cx))
    .button(
        dialog::button(
            "operation-notice-close",
            cx.i18n().text(Message::Close),
            ButtonVariant::Secondary,
        )
        .focus(focus)
        .on_press(move |_, cx| dismiss(&button, cx)),
    );
    let modal = if retry {
        modal.button(
            dialog::button(
                "operation-notice-retry",
                cx.i18n().text(Message::Retry),
                Tone::Neutral.variant(),
            )
            .focus(&retry_focus)
            .on_press(move |_, cx| retry_button.update(cx, |app, cx| app.retry_from_notice(cx))),
        )
    } else {
        modal
    };
    div()
        .absolute()
        .inset_0()
        .on_key_down(move |event, window, cx| {
            match event.keystroke.key.as_str() {
                "escape" | "enter" => dismiss(&keyboard, cx),
                "tab" => dialog::cycle(&order, event.keystroke.modifiers.shift, window, cx),
                _ => {}
            }
            cx.stop_propagation();
        })
        .child(modal)
}

#[cfg(test)]
#[path = "notice/tests/retries.rs"]
mod tests;

#[cfg(test)]
#[path = "notice/tests/lists.rs"]
mod list_tests;
