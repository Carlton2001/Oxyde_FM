//! What an operation asks about an item that failed: its name, its folders and the cause,
//! then Cancel, Skip all, Skip or Retry. The last button holds the keyboard first. A volume
//! without enough room is named instead, with what is missing, and Continue anyway as long as
//! it is not full. Where only the user's rights are missing, Continue takes the place of Retry:
//! the system then asks for an administrator. A deletion asks so once, for all it was refused.
use crate::app::OxydeApp;
use crate::components::{
    administrator_dialog,
    confirmation::{self, Tone},
    dialog,
    modal::Modal,
};
use crate::elements::button::ButtonVariant;
use crate::format::{
    breakable_paths, display_paths, drive_name, error_detail, format_number, space_amounts,
};
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::platform::AdministratorError;
use crate::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;
use oxyde_core::models::error::NotEnoughSpace;
use oxyde_core::utils::path_text::display;
use oxyde_fs::systems::file_ops::{FailedItem, FailedStep, FailureAnswer};
use std::path::Path;

const ICON: &str = "icons/triangle-exclamation-point.svg";

fn folder(message: Message, folder: &Path, theme: OxydeTheme, cx: &App) -> AnyElement {
    let mut args = FluentArgs::new();
    args.set("path", display_paths(&folder.to_string_lossy()));
    confirmation::detail(cx.i18n().text_with_args(message, &args), theme)
}

fn failed(item: &FailedItem, theme: OxydeTheme, cx: &App) -> (SharedString, Vec<AnyElement>) {
    let i18n = cx.i18n();
    let name = item.source.file_name().unwrap_or(item.source.as_os_str());
    let mut args = FluentArgs::new();
    args.set("name", display(&name.to_string_lossy()));
    let question = i18n.text_with_args(
        match item.step {
            FailedStep::Copy => Message::FailedItemCopy,
            FailedStep::Move => Message::FailedItemMove,
            FailedStep::Extraction => Message::FailedItemExtraction,
            FailedStep::Compression => Message::FailedItemCompression,
            FailedStep::Removal | FailedStep::Deletion | FailedStep::Recycling => {
                Message::FailedItemRemoval
            }
        },
        &args,
    );
    let parent = |message, path: &Path| folder(message, path.parent().unwrap_or(path), theme, cx);
    let cause = confirmation::panel(theme, theme.error, i18n.text(Message::DeleteFailureCause))
        .child(
            div()
                .text_color(theme.error)
                .child(breakable_paths(error_detail(&item.cause, i18n))),
        );
    let mut details = vec![
        parent(Message::OpsFrom, &item.source),
        parent(Message::OpsTo, &item.destination),
        cause.into_any_element(),
    ];
    if item.administrator {
        let hint = [administrator_dialog::HINT, Message::AdministratorWhole]
            .map(|message| confirmation::detail(i18n.text(message), theme));
        details.push(div().mt(rems(0.5)).children(hint).into_any_element());
    }
    (question, details)
}

/// What an administrator has to delete: the first names, how many others, and where it goes.
fn refused(item: &FailedItem, theme: OxydeTheme, cx: &App) -> (SharedString, Vec<AnyElement>) {
    let i18n = cx.i18n();
    let counted = |message, count: usize| {
        let mut args = FluentArgs::new();
        args.set("count", count as i64);
        args.set("number", format_number(count as u64, i18n.language()));
        i18n.text_with_args(message, &args)
    };
    let permanent = item.step == FailedStep::Deletion;
    let question = if permanent {
        Message::AdministratorDelete
    } else {
        Message::AdministratorRecycle
    };
    let name = |name: &String| {
        let name = div().min_w_0().truncate().child(display_paths(name));
        name.into_any_element()
    };
    let mut details: Vec<_> = item.names.iter().map(name).collect();
    if item.count > item.names.len() {
        let others = counted(Message::DeleteMore, item.count - item.names.len());
        details.push(confirmation::detail(others, theme));
    }
    // A missing right says no more than the question.
    if item.cause != "error_access_denied" {
        let cause = match AdministratorError::from_message(&item.cause) {
            Some(AdministratorError::Lost(_)) => i18n.text(Message::AdministratorLost),
            _ => error_detail(&item.cause, i18n).into(),
        };
        let panel = confirmation::panel(theme, theme.error, i18n.text(Message::DeleteFailureCause))
            .child(div().text_color(theme.error).child(breakable_paths(cause)));
        details.push(panel.into_any_element());
    }
    let hint = [
        item.skips_trash.then_some(Message::AdministratorNoTrash),
        Some(administrator_dialog::HINT),
    ];
    let hint = hint
        .into_iter()
        .flatten()
        .map(|message| confirmation::detail(i18n.text(message), theme));
    details.push(div().mt(rems(0.5)).children(hint).into_any_element());
    (counted(question, item.count), details)
}

/// Before the first effect, or once the volume is full.
fn out_of_room(
    app: &OxydeApp,
    item: &FailedItem,
    missing: &NotEnoughSpace,
    theme: OxydeTheme,
    cx: &App,
) -> (SharedString, Vec<AnyElement>) {
    let i18n = cx.i18n();
    let volume = match app.places.without_room(missing) {
        Some(drive) => Some(drive_name(drive, cx)),
        None => missing.mount.as_deref().map(|mount| {
            let mount = display_paths(mount);
            // `C:\Photos\` and `\\server\share\`, not `D:\` nor `/`.
            let short = mount.trim_end_matches(std::path::MAIN_SEPARATOR);
            let root = short.is_empty() || short.ends_with(':');
            if root {
                mount
            } else {
                short.to_owned()
            }
        }),
    };
    let question = match volume {
        Some(volume) => {
            let mut args = FluentArgs::new();
            args.set("drive", volume);
            i18n.text_with_args(Message::SpaceLacking, &args)
        }
        None => i18n.text(Message::SystemErrorDiskFull),
    };
    let source = item.source.parent().unwrap_or(&item.source);
    let mut details = vec![
        folder(Message::OpsFrom, source, theme, cx),
        folder(Message::OpsTo, &item.destination, theme, cx),
    ];
    if let Some(amounts) = missing.amounts {
        let lines = space_amounts(amounts, i18n);
        let panel = confirmation::panel(theme, theme.error, i18n.text(Message::SpaceOnVolume))
            .child(lines.needed)
            .children(lines.promised)
            .child(lines.free)
            .child(div().text_color(theme.error).child(lines.missing));
        details.push(panel.into_any_element());
    }
    let hint = confirmation::detail(i18n.text(Message::SpaceHint), theme);
    details.push(div().mt(rems(0.5)).child(hint).into_any_element());
    (question, details)
}

pub(crate) fn render(
    app: &OxydeApp,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let Some(prompt) = app.failed_items.front() else {
        return div();
    };
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let item = &prompt.item;
    let deletion = matches!(item.step, FailedStep::Deletion | FailedStep::Recycling);
    let (question, details) = match NotEnoughSpace::from_message(&item.cause) {
        _ if deletion => refused(item, theme, cx),
        Some(missing) => out_of_room(app, item, &missing, theme, cx),
        None => failed(item, theme, cx),
    };
    // As the confirmation of a deletion.
    let (title, title_icon, icon, tone) = match item.step {
        FailedStep::Deletion => (
            Message::AdministratorTitle,
            administrator_dialog::ICON,
            "icons/trash-off.svg",
            Tone::Danger,
        ),
        FailedStep::Recycling => (
            Message::AdministratorTitle,
            administrator_dialog::ICON,
            "icons/trash.svg",
            Tone::Neutral,
        ),
        _ => (Message::FailedItemTitle, ICON, ICON, Tone::Neutral),
    };
    let warning = (tone == Tone::Danger).then(|| i18n.text(Message::DeleteIrreversible));
    // The rest is deleted already: only these items are kept.
    let declined = deletion.then_some(FailureAnswer::Skip);
    // An answer goes to the question it was given to, even if another one shows since.
    let answers_with = {
        let (operation, number) = (prompt.operation.clone(), item.question);
        move |answer: Option<FailureAnswer>, cx: &mut App| {
            handle.update(cx, |app, cx| {
                app.answer_failed_item(&operation, number, answer, cx)
            })
        }
    };
    let answers = |answer: Option<FailureAnswer>| {
        let answers_with = answers_with.clone();
        move |_: &mut Window, cx: &mut App| answers_with(answer, cx)
    };
    let button = |id, message, variant, focus, answer| {
        dialog::button(id, i18n.text(message), variant)
            .focus(focus)
            .on_press(answers(answer))
    };
    let mut order = vec![prompt.cancel.clone()];
    let mut modal = Modal::new(
        "failed-item",
        i18n.text(title),
        confirmation::body(icon, tone, question, details, warning, theme),
    )
    .title_icon(title_icon)
    .on_close(answers(declined))
    .button(button(
        "failed-item-cancel",
        Message::Cancel,
        ButtonVariant::Secondary,
        &prompt.cancel,
        declined,
    ))
    .action(div().flex_1());
    // Alone, going on without it would be cancelling.
    if item.others {
        order.extend([prompt.skip_all.clone(), prompt.skip.clone()]);
        modal = modal
            .button(button(
                "failed-item-skip-all",
                Message::ConflictSkipAll,
                ButtonVariant::Secondary,
                &prompt.skip_all,
                Some(FailureAnswer::SkipAll),
            ))
            .button(button(
                "failed-item-skip",
                Message::ConflictSkip,
                if item.retry || item.administrator {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Primary
                },
                &prompt.skip,
                Some(FailureAnswer::Skip),
            ));
    }
    if item.anyway {
        order.push(prompt.anyway.clone());
        modal = modal.button(button(
            "failed-item-anyway",
            Message::SpaceAnyway,
            ButtonVariant::Secondary,
            &prompt.anyway,
            Some(FailureAnswer::Anyway),
        ));
    }
    if item.retry {
        order.push(prompt.retry.clone());
        modal = modal.button(button(
            "failed-item-retry",
            Message::Retry,
            ButtonVariant::Primary,
            &prompt.retry,
            Some(FailureAnswer::Retry),
        ));
    }
    if item.administrator {
        order.push(prompt.administrator.clone());
        let answers_with = answers_with.clone();
        modal = modal.button(
            dialog::button(
                "failed-item-administrator",
                i18n.text(Message::AdministratorContinue),
                tone.variant(),
            )
            .focus(&prompt.administrator)
            // Windows marks a shield the buttons that ask for an administrator.
            .when(cfg!(target_os = "windows"), |button| {
                button.icon(administrator_dialog::ICON)
            })
            .on_press(move |window: &mut Window, cx: &mut App| {
                let owner = crate::app::drive_format::native_owner(window);
                let answer = Some(FailureAnswer::Administrator { owner });
                answers_with(answer, cx)
            }),
        );
    }
    let cancel = answers(declined);
    div()
        .absolute()
        .inset_0()
        .on_key_down(move |event, window, cx| {
            match event.keystroke.key.as_str() {
                "escape" => cancel(window, cx),
                "tab" => dialog::cycle(&order, event.keystroke.modifiers.shift, window, cx),
                _ => {}
            }
            cx.stop_propagation();
        })
        .child(modal)
}
