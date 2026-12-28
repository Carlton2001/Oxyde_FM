//! What an operation asks about an item that failed: its name, its folders and the cause,
//! then Cancel, Skip all, Skip or Retry. The last button holds the keyboard first.
use crate::app::OxydeApp;
use crate::components::{
    confirmation::{self, Tone},
    dialog,
    modal::Modal,
};
use crate::elements::button::ButtonVariant;
use crate::format::{breakable_paths, display_paths, error_detail};
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_core::utils::path_text::display;
use oxyde_fs::systems::file_ops::{FailedStep, FailureAnswer};
use std::path::Path;

const ICON: &str = "icons/triangle-exclamation-point.svg";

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
    let name = item.source.file_name().unwrap_or(item.source.as_os_str());
    let mut args = FluentArgs::new();
    args.set("name", display(&name.to_string_lossy()));
    let question = i18n.text_with_args(
        match item.step {
            FailedStep::Copy => Message::FailedItemCopy,
            FailedStep::Move => Message::FailedItemMove,
            FailedStep::Removal => Message::FailedItemRemoval,
        },
        &args,
    );
    let folder = |message, path: &Path| {
        let folder = path.parent().unwrap_or(path);
        let mut args = FluentArgs::new();
        args.set("path", display_paths(&folder.to_string_lossy()));
        confirmation::detail(i18n.text_with_args(message, &args), theme)
    };
    let cause = confirmation::panel(theme, theme.error, i18n.text(Message::DeleteFailureCause))
        .child(
            div()
                .text_color(theme.error)
                .child(breakable_paths(error_detail(&item.cause, i18n))),
        );
    let details = vec![
        folder(Message::OpsFrom, &item.source),
        folder(Message::OpsTo, &item.destination),
        cause.into_any_element(),
    ];
    let answers = |answer: Option<FailureAnswer>| {
        let handle = handle.clone();
        move |_: &mut Window, cx: &mut App| {
            handle.update(cx, |app, cx| app.answer_failed_item(answer, cx))
        }
    };
    let button = |id, message, variant, focus, answer| {
        dialog::button(id, i18n.text(message), variant)
            .focus(focus)
            .on_press(answers(answer))
    };
    let mut order = vec![prompt.cancel.clone()];
    let mut modal = Modal::new(
        "failed-item",
        i18n.text(Message::FailedItemTitle),
        confirmation::body(ICON, Tone::Neutral, question, details, None, theme),
    )
    .title_icon(ICON)
    .on_close(answers(None))
    .button(button(
        "failed-item-cancel",
        Message::Cancel,
        ButtonVariant::Secondary,
        &prompt.cancel,
        None,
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
                if item.retry {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Primary
                },
                &prompt.skip,
                Some(FailureAnswer::Skip),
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
    let cancel = answers(None);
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
