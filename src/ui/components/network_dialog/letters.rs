use super::update_letter_scroll;
use crate::ui::app::{network::drive_letter_used, OxydeApp};
use crate::ui::components::scrollbar::{render_scrollbar_on_track, ScrollbarAxis};
use crate::ui::i18n::{FluentArgs, I18nContext, Message};
use crate::ui::scale::rem_pixels;
use crate::ui::theme::ThemeContext;
use gpui::{prelude::*, *};

pub(super) fn render(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let dialog = view.network_dialog.as_ref().expect("network dialog");
    let theme = *cx.theme();
    // Four and a half entries show, so the list reads as scrollable.
    let entry = crate::ui::style::MENU_ITEM_HEIGHT;
    let viewport = entry * 4.5;
    let viewport_h = rem_pixels(viewport).as_f32();
    let content_h = rem_pixels(entry).as_f32() * 26.0;
    let mut choices = crate::ui::components::select_menu::surface(theme)
        .id("network-letter-options")
        .w(crate::ui::components::select_menu::list_width(
            dialog
                .letter_bounds
                .map_or(px(0.0), |bounds| bounds.size.width),
        ))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .h(viewport + crate::ui::components::select_menu::chrome());
    let refresh = handle.clone();
    let mut rows = div()
        .id("network-letter-scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&dialog.letter_scroll)
        .pr(crate::ui::components::select_menu::scrollbar_content_inset())
        .on_scroll(move |_, _, cx| refresh.update(cx, |_, cx| cx.notify()));
    let letters = ('A'..='Z')
        .rev()
        .map(|character| {
            let value = format!("{character}:");
            let used = drive_letter_used(&value, &dialog.drives);
            (value, used)
        })
        .collect::<Vec<_>>();
    let initial = letters
        .iter()
        .filter(|(_, used)| !used)
        .position(|(value, _)| dialog.letter.as_ref() == Some(value));
    for (index, (value, used)) in letters.into_iter().enumerate() {
        let description = dialog
            .drives
            .iter()
            .find(|drive| drive.path.to_ascii_uppercase().starts_with(&value))
            .map(|drive| {
                drive.remote_path.clone().unwrap_or_else(|| {
                    if drive.label == "Local Disk" {
                        let mut args = FluentArgs::new();
                        args.set("drive", value.clone());
                        cx.i18n()
                            .text_with_args(Message::LocalDrive, &args)
                            .to_string()
                    } else {
                        drive.label.clone()
                    }
                })
            });
        let selected = dialog.letter.as_ref() == Some(&value);
        let h = handle.clone();
        let key_handle = handle.clone();
        let key_value = value.clone();
        let key_action = std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
            key_handle.update(cx, |view, cx| {
                if let Some(dialog) = &mut view.network_dialog {
                    if !used && !dialog.busy {
                        dialog.letter = Some(key_value.clone());
                        dialog.letter_open = false;
                        cx.notify();
                    }
                }
            });
        });
        let row = crate::ui::components::select_menu::choice(
            div().id(("network-letter-option", index)),
            theme,
            selected,
            !used,
        )
        .child(value.clone())
        .on_click(move |_, _, cx| {
            h.update(cx, |view, cx| {
                if let Some(dialog) = &mut view.network_dialog {
                    if !used && !dialog.busy {
                        dialog.letter = Some(value.clone());
                        dialog.letter_open = false;
                        cx.notify();
                    }
                }
            })
        })
        .when_some(description, |row, description| {
            row.child(
                div()
                    .flex_1()
                    .text_align(TextAlign::Right)
                    .text_size(rems(0.6875))
                    .text_ellipsis()
                    .child(description),
            )
        });
        rows = rows.child(if used || dialog.busy {
            row.into_any_element()
        } else {
            crate::ui::components::popup::keyboard::item(
                row,
                key_action,
                None,
                Some((dialog.letter_scroll.clone(), index)),
            )
            .start_at(initial)
            .into_any_element()
        });
    }
    choices = choices.child(div().relative().size_full().child(rows).child(
        crate::ui::components::select_menu::scrollbar_overlay().child(render_scrollbar_on_track(
            theme,
            handle.clone(),
            ScrollbarAxis::Vertical,
            viewport_h,
            content_h,
            -dialog.letter_scroll.offset().y.as_f32(),
            dialog.letter_scroll_drag.is_some(),
            "network-letters".into(),
            None,
            crate::ui::components::select_menu::scrollbar_track_size(viewport_h),
            crate::ui::components::select_menu::scrollbar_track_shape(),
            dialog.letter_scroll.clone(),
            |view, track, viewport, content, position, cx| {
                if let Some(dialog) = &mut view.network_dialog {
                    dialog.letter_scroll_drag = Some((track, viewport, content));
                    update_letter_scroll(view, position, cx);
                }
            },
        )),
    ));
    let mouse = handle.clone();
    choices = choices.child(
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let mouse_move = mouse.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        mouse_move.update(cx, |view, cx| {
                            if view
                                .network_dialog
                                .as_ref()
                                .is_some_and(|dialog| dialog.letter_scroll_drag.is_some())
                            {
                                if event.dragging() {
                                    update_letter_scroll(
                                        view,
                                        crate::ui::components::popup::owner_point(
                                            window,
                                            cx,
                                            event.position,
                                        ),
                                        cx,
                                    );
                                } else if let Some(dialog) = &mut view.network_dialog {
                                    dialog.letter_scroll_drag = None;
                                    cx.notify();
                                }
                            }
                        });
                    }
                });
                let mouse_up = mouse.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        mouse_up.update(cx, |view, cx| {
                            if let Some(dialog) = &mut view.network_dialog {
                                if dialog.letter_scroll_drag.take().is_some() {
                                    cx.notify();
                                }
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .size_0(),
    );
    choices.into_any_element()
}
