//! Asks to continue an action as administrator, once the user's rights refused it: what is
//! done, where, and that the system asks next. Continue has the keyboard first.
use crate::app::administered::AdministeredWork;
use crate::app::OxydeApp;
use crate::components::{
    confirmation::{self, Tone},
    dialog,
    modal::Modal,
};
use crate::elements::button::ButtonVariant;
use crate::format::{display_paths, format_number};
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_core::utils::path_text::display;
use oxyde_fs::commands::administered::Replay;
use oxyde_fs::models::transaction::TransactionType;

pub(crate) const ICON: &str = "icons/shield.svg";

/// What the system asks next.
pub(super) const HINT: Message = if cfg!(target_os = "windows") {
    Message::AdministratorHintWindows
} else {
    Message::AdministratorHintLinux
};

fn question(work: &AdministeredWork) -> Message {
    match work {
        AdministeredWork::Rename { .. } => Message::AdministratorRename,
        AdministeredWork::Create { item, .. } if item.is_dir() => Message::AdministratorNewFolder,
        AdministeredWork::Create { .. } => Message::AdministratorNewFile,
        AdministeredWork::Replay { entry, replay } => match (replay, entry.kind) {
            (Replay::Undo, TransactionType::Rename) => Message::AdministratorUndoRename,
            (Replay::Undo, TransactionType::Copy) => Message::AdministratorUndoCopy,
            (Replay::Undo, TransactionType::Move) => Message::AdministratorUndoMove,
            (Replay::Undo, TransactionType::Delete) => Message::AdministratorUndoDelete,
            (Replay::Undo, _) => Message::AdministratorUndoNewFolder,
            (Replay::Redo, TransactionType::Rename) => Message::AdministratorRename,
            (Replay::Redo, _) => Message::AdministratorRedoNewFolder,
        },
        AdministeredWork::Restore { .. } => Message::AdministratorRestore,
        AdministeredWork::Link { .. } => {
            if cfg!(target_os = "windows") {
                Message::AdministratorNewShortcut
            } else {
                Message::AdministratorNewLink
            }
        }
    }
}

pub(crate) fn render(
    app: &OxydeApp,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let Some(prompt) = app.administrator_prompts.front() else {
        return div();
    };
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let item = prompt.work.item();
    let name = item.file_name().unwrap_or(item.as_os_str());
    let mut named = FluentArgs::new();
    named.set("name", display(&name.to_string_lossy()));
    let count = prompt.work.count();
    named.set("count", count as i64);
    named.set("number", format_number(count as u64, i18n.language()));
    let place = prompt.work.place().map(|folder| {
        let mut place = FluentArgs::new();
        place.set("value", display_paths(&folder.to_string_lossy()));
        confirmation::detail(i18n.text_with_args(Message::TooltipLocation, &place), theme)
    });
    let hint = div()
        .mt(rems(0.5))
        .child(confirmation::detail(i18n.text(HINT), theme))
        .into_any_element();
    let details = place.into_iter().chain([hint]).collect();
    let answer = |agreed: bool| {
        let handle = handle.clone();
        move |_: &mut Window, cx: &mut App| {
            handle.update(cx, |app, cx| app.answer_administrator(agreed, cx))
        }
    };
    let modal = Modal::new(
        "administrator",
        i18n.text(Message::AdministratorTitle),
        confirmation::body(
            ICON,
            Tone::Neutral,
            i18n.text_with_args(question(&prompt.work), &named),
            details,
            None,
            theme,
        ),
    )
    .title_icon(ICON)
    .on_close(answer(false))
    .button(
        dialog::button(
            "administrator-cancel",
            i18n.text(Message::Cancel),
            ButtonVariant::Secondary,
        )
        .focus(&prompt.cancel)
        .on_press(answer(false)),
    )
    .button(
        dialog::button(
            "administrator-continue",
            i18n.text(Message::AdministratorContinue),
            Tone::Neutral.variant(),
        )
        .focus(&prompt.confirm)
        // Windows marks a shield the buttons that ask for an administrator.
        .when(cfg!(target_os = "windows"), |button| button.icon(ICON))
        .on_press(answer(true)),
    );
    let order = [prompt.cancel.clone(), prompt.confirm.clone()];
    let cancel = answer(false);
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
