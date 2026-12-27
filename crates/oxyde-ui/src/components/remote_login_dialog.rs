//! Credentials a remote server asks for while its share mounts, as GTK's mount dialog,
//! or its question with choices, such as accepting an unknown SFTP host key.
use crate::app::OxydeApp;
use crate::components::dialog;
use crate::components::modal::{form_row, Modal};
use crate::components::password_save;
use crate::elements::button::ButtonVariant;
use crate::elements::pointer_click::PointerClickExt;
use crate::i18n::{I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

const ANONYMOUS: usize = 0;
const REMEMBER: usize = 1;
const CANCEL: usize = 2;
const CONNECT: usize = 3;

pub(crate) fn render_remote_login_dialog(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let login = view.remote_login.as_ref().expect("remote login");
    if !login.prompt.choices.is_empty() {
        return render_question(view, handle, cx).into_any_element();
    }
    let theme = *cx.theme();
    let prompt = &login.prompt;
    // GVfs puts a title line first, which the dialog title already says.
    let message = prompt
        .message
        .split_once('\n')
        .map_or(prompt.message.as_str(), |(_, rest)| rest)
        .trim()
        .to_string();
    let mut body = div()
        .flex()
        .flex_col()
        .gap(rems(0.375))
        .child(div().pb(rems(0.375)).child(message));
    if prompt.anonymous {
        let toggle = handle.clone();
        body = body.child(
            div()
                .id("remote-anonymous")
                .track_focus(&login.controls[ANONYMOUS])
                .flex()
                .items_center()
                .gap(rems(0.5))
                .py_1()
                .on_pointer_click(move |_, window, cx| {
                    toggle.update(cx, |view, cx| {
                        if let Some(login) = &view.remote_login {
                            window.focus(&login.controls[ANONYMOUS], cx);
                        }
                        view.toggle_remote_anonymous(cx);
                    })
                })
                .child(crate::elements::focus_ring::focus_ring(
                    crate::elements::checkbox::checkbox(theme, login.anonymous, false),
                    crate::elements::focus_ring::keyboard_focused(
                        &login.controls[ANONYMOUS],
                        window,
                    ),
                    false,
                    theme,
                ))
                .child(cx.i18n().text(Message::RemoteAnonymous)),
        );
    }
    for (index, needed, label) in [
        (0, prompt.needs_user, Message::NetworkUsername),
        (1, prompt.needs_domain, Message::RemoteDomain),
        (2, prompt.needs_password, Message::NetworkPassword),
    ] {
        if !needed {
            continue;
        }
        let input = login.inputs[index].clone();
        let field = if login.anonymous {
            let value = &login.values[index];
            let shown = if index == 2 && !login.revealed {
                "*".repeat(value.chars().count())
            } else {
                value.clone()
            };
            crate::components::input::read_only_field(shown, cx).into_any_element()
        } else if index == 2 {
            let reveal = handle.clone();
            crate::components::input::password_field(
                &input,
                "remote-password-reveal",
                login.revealed,
                move |_, cx| reveal.update(cx, |view, cx| view.toggle_remote_password_reveal(cx)),
                window,
                cx,
            )
            .into_any_element()
        } else {
            input.into_any_element()
        };
        body = body.child(form_row(cx.i18n().text(label), field, cx));
    }
    if prompt.saving && !login.anonymous {
        let select = handle.clone();
        let choices = password_save::choices(
            "remote-remember",
            login.save,
            &login.controls[REMEMBER],
            move |save, cx| {
                select.update(cx, |view, cx| view.set_remote_password_save(save, cx));
            },
            window,
            cx,
        );
        body = body.child(form_row(SharedString::default(), choices, cx));
    }
    if prompt.retry {
        body = body.child(crate::components::modal::field_error(
            cx.i18n().text(Message::RemoteRetry),
            theme,
        ));
    }
    let cancel = handle.clone();
    let submit = handle.clone();
    let close = handle.clone();
    let modal = Modal::new(
        "remote-login",
        cx.i18n().text(Message::RemoteLoginTitle),
        body,
    )
    .title_icon("icons/server.svg")
    .on_close(move |window, cx| {
        close.update(cx, |view, cx| view.answer_remote_login(true, window, cx))
    })
    .button(
        dialog::button(
            "remote-cancel",
            cx.i18n().text(Message::Cancel),
            ButtonVariant::Secondary,
        )
        .focus(&login.controls[CANCEL])
        .on_press(move |window, cx| {
            cancel.update(cx, |view, cx| view.answer_remote_login(true, window, cx))
        }),
    )
    .button(
        dialog::button(
            "remote-connect",
            cx.i18n().text(Message::RemoteConnect),
            ButtonVariant::Primary,
        )
        .focus(&login.controls[CONNECT])
        .on_press(move |window, cx| {
            submit.update(cx, |view, cx| view.answer_remote_login(false, window, cx))
        }),
    );
    let keyboard = handle.clone();
    div()
        .absolute()
        .inset_0()
        .track_focus(&login.focus)
        .on_key_down(move |event, window, cx| {
            keyboard.update(cx, |view, cx| {
                let Some(login) = &view.remote_login else {
                    return;
                };
                let focused = |control: usize| login.controls[control].is_focused(window);
                match event.keystroke.key.as_str() {
                    "escape" => view.answer_remote_login(true, window, cx),
                    "tab" => {
                        let prompt = &login.prompt;
                        let mut order = Vec::new();
                        if prompt.anonymous {
                            order.push(login.controls[ANONYMOUS].clone());
                        }
                        if !login.anonymous {
                            for (index, needed) in [
                                prompt.needs_user,
                                prompt.needs_domain,
                                prompt.needs_password,
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if needed {
                                    order.push(login.inputs[index].read(cx).focus_handle.clone());
                                }
                            }
                            if prompt.saving {
                                order.push(login.controls[REMEMBER].clone());
                            }
                        }
                        order.extend(login.controls[CANCEL..].iter().cloned());
                        dialog::cycle(&order, event.keystroke.modifiers.shift, window, cx);
                    }
                    "space" if focused(ANONYMOUS) => view.toggle_remote_anonymous(cx),
                    "enter" => view.answer_remote_login(false, window, cx),
                    key if focused(REMEMBER) => {
                        let Some(save) = password_save::stepped(login.save, key) else {
                            return;
                        };
                        view.set_remote_password_save(save, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
            })
        })
        .child(modal)
        .into_any_element()
}

/// GVfs's question, its answers as buttons in its order; Escape refuses.
fn render_question(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let login = view.remote_login.as_ref().expect("remote question");
    // GVfs's first line is a heading, such as « Identity verification failed ».
    let (heading, text) = login
        .prompt
        .message
        .split_once('\n')
        .unwrap_or(("", login.prompt.message.as_str()));
    let body = div()
        .flex()
        .flex_col()
        .gap(rems(0.5))
        .when(!heading.trim().is_empty(), |body| {
            body.child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(heading.trim().to_string()),
            )
        })
        .children(
            text.split("\n\n")
                .map(|paragraph| div().child(paragraph.trim().to_string())),
        );
    let close = handle.clone();
    let mut modal = Modal::new(
        "remote-question",
        cx.i18n().text(Message::RemoteQuestionTitle),
        body,
    )
    .title_icon("icons/server.svg")
    .on_close(move |window, cx| {
        close.update(cx, |view, cx| view.answer_remote_login(true, window, cx))
    });
    for (index, choice) in login.prompt.choices.iter().enumerate() {
        let answer = handle.clone();
        modal = modal.button(
            dialog::button(
                ("remote-choice", index),
                choice.clone(),
                ButtonVariant::Secondary,
            )
            .focus(&login.controls[index])
            .on_press(move |window, cx| {
                answer.update(cx, |view, cx| {
                    view.answer_remote_question(index, window, cx)
                })
            }),
        );
    }
    let keyboard = handle.clone();
    div()
        .absolute()
        .inset_0()
        .track_focus(&login.focus)
        .on_key_down(move |event, window, cx| {
            keyboard.update(cx, |view, cx| {
                let Some(login) = &view.remote_login else {
                    return;
                };
                match event.keystroke.key.as_str() {
                    "escape" => view.answer_remote_login(true, window, cx),
                    "tab" | "left" | "right" => {
                        let back = event.keystroke.modifiers.shift || event.keystroke.key == "left";
                        dialog::cycle(&login.controls, back, window, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
            })
        })
        .child(modal)
}
