//! The window asking the password of an encrypted archive or volume, as File Roller asks it.
use crate::app::password_prompt::{PasswordAsker, PasswordPrompt};
use crate::app::OxydeApp;
use crate::components::dialog;
use crate::components::modal::{form_row, Modal};
use crate::components::sidebar::volume_row;
use crate::elements::button::ButtonVariant;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

const CANCEL: usize = 0;
const UNLOCK: usize = 1;

pub(crate) fn render_archive_password(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let prompt = view.archive_password.as_ref().expect("archive password");
    let name = prompt.archive.file_name().map_or_else(
        || prompt.archive.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let asked = Asked {
        id: "archive-password",
        title: Message::ArchivePasswordTitle,
        message: Message::ArchivePasswordPrompt,
        name,
    };
    let asker = crate::app::archive_password::ASKER;
    render(&prompt.field, asked, asker, handle, window, cx).into_any_element()
}

pub(crate) fn render_volume_password(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let prompt = view.volume_password.as_ref().expect("volume password");
    let asked = Asked {
        id: "volume-password",
        title: Message::VolumePasswordTitle,
        message: Message::VolumePasswordPrompt,
        name: volume_row::name(&prompt.volume, cx),
    };
    let asker = crate::app::volume_password::ASKER;
    render(&prompt.field, asked, asker, handle, window, cx).into_any_element()
}

struct Asked {
    /// Starts the identifiers of the window's elements.
    id: &'static str,
    title: Message,
    /// Takes the name of what is protected.
    message: Message,
    name: String,
}

fn render(
    prompt: &PasswordPrompt,
    asked: Asked,
    asker: PasswordAsker,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let theme = *cx.theme();
    let id = |part: &str| SharedString::from(format!("{}-{part}", asked.id));
    let mut args = FluentArgs::new();
    args.set("name", asked.name);
    if prompt.refocus.take() {
        let focus = prompt.input.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
    }
    let reveal = handle.clone();
    let field = crate::components::input::password_field(
        &prompt.input,
        id("prompt-reveal"),
        prompt.revealed,
        move |_, cx| {
            reveal.update(cx, |view, cx| {
                if let Some(prompt) = (asker.prompt)(view) {
                    prompt.toggle_reveal(cx);
                    cx.notify();
                }
            })
        },
        window,
        cx,
    );
    let field = if prompt.wrong || prompt.too_long {
        field
            .with_animation(
                id(&format!("shake-{}", prompt.shake_id)),
                Animation::new(std::time::Duration::from_millis(300)),
                |field, delta| {
                    let amplitude = (1.0 - delta) * crate::scale::logical(8.0);
                    let offset = (delta * std::f32::consts::PI * 6.0).sin() * amplitude;
                    field.relative().left(px(offset))
                },
            )
            .into_any_element()
    } else {
        field.into_any_element()
    };
    let mut body = div()
        .flex()
        .flex_col()
        .gap(rems(0.375))
        .child(
            div()
                .pb(rems(0.375))
                .child(cx.i18n().text_with_args(asked.message, &args)),
        )
        .child(form_row(
            cx.i18n().text(Message::NetworkPassword),
            field,
            cx,
        ));
    if prompt.too_long {
        body = body.child(crate::components::modal::field_error(
            cx.i18n().text(Message::ArchivePasswordTooLong),
            theme,
        ));
    } else if prompt.wrong {
        body = body.child(crate::components::modal::field_error(
            cx.i18n().text(Message::ArchivePasswordWrong),
            theme,
        ));
    }
    let answer = move |cancel: bool| {
        let handle = handle.clone();
        move |window: &mut Window, cx: &mut App| {
            handle.update(cx, |view, cx| (asker.answer)(view, cancel, window, cx))
        }
    };
    let modal = Modal::new(asked.id, cx.i18n().text(asked.title), body)
        .title_icon("icons/key.svg")
        .on_close(answer(true))
        .button(
            dialog::button(
                id("cancel"),
                cx.i18n().text(Message::Cancel),
                ButtonVariant::Secondary,
            )
            .focus(&prompt.controls[CANCEL])
            .on_press(answer(true)),
        )
        .button(
            dialog::button(
                id("unlock"),
                cx.i18n().text(Message::ArchivePasswordUnlock),
                ButtonVariant::Primary,
            )
            .focus(&prompt.controls[UNLOCK])
            .enabled(!prompt.value.is_empty() && !prompt.checking)
            .on_press(answer(false)),
        );
    let order = [
        prompt.input.read(cx).focus_handle.clone(),
        prompt.controls[CANCEL].clone(),
        prompt.controls[UNLOCK].clone(),
    ];
    let (cancel, submit) = (answer(true), answer(false));
    div()
        .absolute()
        .inset_0()
        .track_focus(&prompt.focus)
        .on_key_down(move |event, window, cx| {
            match event.keystroke.key.as_str() {
                "escape" => cancel(window, cx),
                "tab" => dialog::cycle(&order, event.keystroke.modifiers.shift, window, cx),
                "enter" => submit(window, cx),
                _ => return,
            }
            cx.stop_propagation();
        })
        .child(modal)
}
