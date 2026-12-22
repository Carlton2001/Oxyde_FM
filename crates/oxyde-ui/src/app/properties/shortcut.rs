use super::PropertiesWindow;
use super::{general, PropertiesDialog};
use crate::i18n::{I18nContext, Message};
use crate::theme::OxydeTheme;
use crate::theme::ThemeContext;
use gpui::*;

pub(super) fn fields(
    mut body: Div,
    dialog: &PropertiesDialog,
    handle: &Entity<PropertiesWindow>,
    compact: bool,
    theme: OxydeTheme,
    cx: &mut Context<PropertiesWindow>,
) -> Div {
    for (index, message) in [
        Message::ShortcutTarget,
        Message::ShortcutArguments,
        Message::ShortcutWorkingDirectory,
        Message::ShortcutComment,
    ]
    .into_iter()
    .enumerate()
    {
        body = body.child(crate::components::modal::responsive_form_row(
            cx.i18n().text(message),
            div()
                .flex_1()
                .min_w_0()
                .child(dialog.shortcut_inputs[index].clone()),
            rems(6.0),
            compact,
            cx,
        ));
    }
    let picker = handle.clone();
    let measure = handle.clone();
    body =
        body.child(general::divider(theme))
            .child(crate::components::modal::responsive_form_row(
                cx.i18n().text(Message::ShortcutRun),
                crate::components::select_menu::trigger(
                    "shortcut-run",
                    cx.i18n().text(run_window_message(dialog.run_window)),
                    false,
                    !dialog.saving,
                    cx,
                )
                .track_focus(&dialog.run_focus)
                .focus(move |style| style.border_color(theme.accent))
                .flex_1()
                .child(
                    canvas(
                        |bounds, _, _| bounds,
                        move |bounds, _, _, cx| {
                            measure.update(cx, |this, _| {
                                if let Some(dialog) = &mut this.properties_dialog {
                                    dialog.run_bounds = Some(bounds);
                                }
                            })
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                )
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    picker.update(cx, |this, cx| {
                        if let Some(dialog) = &mut this.properties_dialog {
                            if !dialog.saving {
                                window.focus(&dialog.run_focus, cx);
                                dialog.run_menu = dialog.run_menu.is_none().then_some(
                                    dialog
                                        .run_bounds
                                        .map(crate::components::select_menu::list_origin)
                                        .unwrap_or(event.position),
                                );
                                cx.notify();
                            }
                        }
                    });
                }),
                rems(6.0),
                compact,
                cx,
            ));
    body
}

pub(super) fn run_menu(
    mut body: Div,
    dialog: &PropertiesDialog,
    handle: &Entity<PropertiesWindow>,
    theme: OxydeTheme,
    window: &mut Window,
    cx: &mut Context<PropertiesWindow>,
) -> Div {
    if let Some(position) = dialog
        .run_menu
        .filter(|_| crate::components::popup::supported(window, cx))
    {
        let bounds = dialog
            .run_bounds
            .unwrap_or(Bounds::new(position, size(px(0.0), px(0.0))));
        crate::components::popup::show(
            "shortcut-run",
            crate::components::popup::PopupAnchor::element(bounds),
            handle.clone(),
            window,
            cx,
            |view| {
                view.properties_dialog.as_ref().is_some_and(|dialog| {
                    dialog.run_menu.is_some() && dialog.tab == super::PropertiesTab::Shortcut
                })
            },
            |view, _, cx| {
                let (mode, width) =
                    view.properties_dialog
                        .as_ref()
                        .map_or((1, px(0.0)), |dialog| {
                            (
                                dialog.run_window,
                                dialog
                                    .run_bounds
                                    .map_or(px(0.0), |bounds| bounds.size.width),
                            )
                        });
                run_choices(&cx.entity(), *cx.theme(), mode, width, cx).into_any_element()
            },
            |view, _, cx| {
                if let Some(dialog) = &mut view.properties_dialog {
                    dialog.run_menu = None;
                    cx.notify();
                }
            },
        );
        return body;
    }
    if let Some(position) = dialog.run_menu {
        let menu = run_choices(
            handle,
            theme,
            dialog.run_window,
            dialog
                .run_bounds
                .map_or(px(0.0), |bounds| bounds.size.width),
            cx,
        );
        let (close, shut) = (handle.clone(), handle.clone());
        let shut = std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
            shut.update(cx, |this, cx| {
                if let Some(dialog) = &mut this.properties_dialog {
                    dialog.run_menu = None;
                    cx.notify();
                }
            })
        });
        body = body.child(deferred(
            anchored().position(position).snap_to_window().child(
                crate::components::popup::keyboard::integrated(
                    "shortcut-run",
                    shut,
                    menu.on_mouse_down_out(move |event, _, cx| {
                        close.update(cx, |this, cx| {
                            if let Some(dialog) = &mut this.properties_dialog {
                                if dialog
                                    .run_bounds
                                    .is_some_and(|bounds| bounds.contains(&event.position))
                                {
                                    return;
                                }
                                dialog.run_menu = None;
                                cx.notify();
                            }
                        })
                    }),
                ),
            ),
        ));
    }
    body
}

fn run_choices(
    handle: &Entity<PropertiesWindow>,
    theme: OxydeTheme,
    selected_mode: i32,
    width: Pixels,
    cx: &mut Context<PropertiesWindow>,
) -> Div {
    let mut menu = crate::components::select_menu::surface(theme)
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .w(crate::components::select_menu::list_width(width));
    let modes = [1, 3, 7];
    let initial = modes.iter().position(|&mode| mode == selected_mode);
    for mode in modes {
        let choice = handle.clone();
        let key_choice = handle.clone();
        let key_action = std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
            key_choice.update(cx, |this, cx| {
                if let Some(dialog) = &mut this.properties_dialog {
                    dialog.run_window = mode;
                    dialog.run_menu = None;
                    cx.notify();
                }
            });
        });
        menu = menu.child(
            crate::components::popup::keyboard::item(
                crate::components::select_menu::choice(
                    div().id(("shortcut-run-mode", mode as usize)),
                    theme,
                    selected_mode == mode,
                    true,
                )
                .child(cx.i18n().text(run_window_message(mode)))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    choice.update(cx, |this, cx| {
                        if let Some(dialog) = &mut this.properties_dialog {
                            dialog.run_window = mode;
                            dialog.run_menu = None;
                            cx.notify();
                        }
                    })
                }),
                key_action,
                None,
                None,
            )
            .start_at(initial),
        );
    }
    menu
}

fn run_window_message(mode: i32) -> Message {
    match mode {
        3 => Message::ShortcutMaximized,
        7 => Message::ShortcutMinimized,
        _ => Message::ShortcutNormal,
    }
}
