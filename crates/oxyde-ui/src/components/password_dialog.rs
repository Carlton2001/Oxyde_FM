//! The window asking the password of an encrypted archive or volume, as File Roller asks it.
use crate::app::password_prompt::{PasswordAsker, PasswordPrompt};
use crate::app::volume_password::VolumePasswordPrompt;
use crate::app::OxydeApp;
use crate::components::dialog;
use crate::components::modal::{form_row, Modal};
use crate::components::password_save;
use crate::components::sidebar::volume_row;
use crate::elements::button::ButtonVariant;
use crate::elements::pointer_click::PointerClickExt;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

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
    render(
        &prompt.field,
        asked,
        Extra::default(),
        asker,
        handle,
        window,
        cx,
    )
    .into_any_element()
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
    let extra = volume_extra(prompt, &handle, window, cx);
    render(&prompt.field, asked, extra, asker, handle, window, cx).into_any_element()
}

/// Whether to keep the password, and what VeraCrypt may need with it, as Nautilus asks them.
fn volume_extra(
    prompt: &VolumePasswordPrompt,
    handle: &Entity<OxydeApp>,
    window: &Window,
    cx: &App,
) -> Extra {
    let theme = *cx.theme();
    let mut extra = Extra {
        blocked: prompt.pim().is_none(),
        working: prompt.veracrypt.is_some() && prompt.field.checking,
        ..Default::default()
    };
    if let Some(veracrypt) = &prompt.veracrypt {
        let toggle = handle.clone();
        let hidden = div()
            .id("volume-password-hidden")
            .track_focus(&veracrypt.hidden_focus)
            .flex()
            .items_center()
            .gap(rems(0.5))
            .py_1()
            .min_w_0()
            .child(crate::elements::focus_ring::focus_ring(
                crate::elements::checkbox::checkbox(theme, veracrypt.hidden, false),
                crate::elements::focus_ring::keyboard_focused(&veracrypt.hidden_focus, window),
                false,
                theme,
            ))
            .child(
                div()
                    .min_w_0()
                    .child(cx.i18n().text(Message::VolumePasswordHidden)),
            )
            .on_pointer_click(move |_, window, cx| {
                toggle.update(cx, |view, cx| view.toggle_hidden_volume(window, cx))
            });
        extra.rows.extend([
            form_row("PIM".into(), veracrypt.pim.clone(), cx).into_any_element(),
            form_row(SharedString::default(), hidden, cx).into_any_element(),
        ]);
        extra.stops.extend([
            veracrypt.pim.read(cx).focus_handle.clone(),
            veracrypt.hidden_focus.clone(),
        ]);
    }
    if let Some((save, focus)) = &prompt.save {
        let select = handle.clone();
        let choices = password_save::choices(
            "volume-remember",
            *save,
            focus,
            move |save, cx| select.update(cx, |view, cx| view.set_volume_password_save(save, cx)),
            window,
            cx,
        );
        extra
            .rows
            .push(form_row(SharedString::default(), choices, cx).into_any_element());
        extra.stops.push(focus.clone());
    }
    let keys = handle.clone();
    extra.key = Some(Rc::new(move |key, window, cx| {
        keys.update(cx, |view, cx| {
            view.press_volume_password_key(key, window, cx)
        })
    }));
    extra
}

/// Handles a key pressed in the window; false leaves it to the others.
type KeyPress = Rc<dyn Fn(&str, &mut Window, &mut App) -> bool>;

/// What a window asks beside the password.
#[derive(Default)]
struct Extra {
    /// Under the password field, with their focus stops.
    rows: Vec<AnyElement>,
    stops: Vec<FocusHandle>,
    key: Option<KeyPress>,
    /// Something typed there cannot be sent.
    blocked: bool,
    /// The check is long enough to say that it runs.
    working: bool,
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
    extra: Extra,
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
        ))
        .children(extra.rows);
    if extra.working {
        body = body.child(
            div()
                .text_color(theme.text_muted)
                .child(cx.i18n().text(Message::NetworkWorking)),
        );
    } else if prompt.too_long {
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
            .enabled(!prompt.value.is_empty() && !prompt.checking && !extra.blocked)
            .on_press(answer(false)),
        );
    let mut order = vec![prompt.input.read(cx).focus_handle.clone()];
    order.extend(extra.stops);
    order.extend(prompt.controls.iter().cloned());
    let press = extra.key;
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
                key if press.as_ref().is_some_and(|press| press(key, window, cx)) => {}
                _ => return,
            }
            cx.stop_propagation();
        })
        .child(modal)
}
