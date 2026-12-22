use super::{controls::choice, SettingsPicker};
use crate::app::OxydeApp;
use crate::components::popup;
use crate::i18n::{I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

const FORMATS: [(&str, &str); 8] = OxydeApp::ARCHIVE_FORMATS;

fn choices(view: &OxydeApp, handle: Entity<OxydeApp>, cx: &App) -> AnyElement {
    let theme = *cx.theme();
    let current = view.default_archive_format();
    let initial = FORMATS.iter().position(|&(format, _)| format == current);
    let trigger = view
        .archive_format_bounds
        .map_or(px(0.0), |bounds| bounds.size.width);
    crate::components::select_menu::surface(theme)
        // Its names are a few letters: the list keeps the button's width, below the usual minimum.
        .w(trigger)
        .children(FORMATS.map(|(format, label)| {
            let handle = handle.clone();
            choice(format, label.into(), current == format, theme, move |cx| {
                handle.update(cx, |view, cx| {
                    view.archive_format_bounds = None;
                    view.set_default_archive_format(format, cx);
                });
            })
            .start_at(initial)
        }))
        .into_any_element()
}

pub(super) fn render(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let bounds = Rc::new(Cell::new(None));
    let paint_bounds = bounds.clone();
    let paint_handle = handle.clone();
    let action_handle = handle.clone();
    let action = Rc::new(move |_: &mut Window, cx: &mut App| {
        action_handle.update(cx, |view, cx| {
            view.archive_format_bounds = if view.archive_format_bounds.is_some() {
                None
            } else {
                bounds.get()
            };
            cx.notify();
        });
    });
    let pointer = action.clone();
    let label = FORMATS
        .iter()
        .find(|(format, _)| *format == view.default_archive_format())
        .unwrap()
        .1;
    let control =
        crate::components::select_menu::trigger("default-archive-format", label, false, true, cx)
            .w(crate::components::select_menu::TRIGGER_MIN_WIDTH)
            .child(
                canvas(
                    |bounds, _, _| bounds,
                    move |_, bounds, window, cx| {
                        let bounds = popup::owner_bounds(window, cx, bounds);
                        paint_bounds.set(Some(bounds));
                        paint_handle.update(cx, |view, cx| {
                            if view
                                .archive_format_bounds
                                .is_some_and(|previous| previous != bounds)
                            {
                                view.archive_format_bounds = Some(bounds);
                                cx.notify();
                            }
                        });
                    },
                )
                .absolute()
                .left_0()
                .top_0()
                .size_full(),
            )
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                pointer(window, cx);
            });
    let row = div()
        .flex()
        .items_center()
        .gap(rems(0.5))
        .px(rems(0.375))
        .py(rems(0.5))
        // The label wraps in a narrow pane rather than push the list out of it.
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(cx.i18n().text(Message::DefaultArchiveFormat)),
        )
        .child(popup::keyboard::item(control.flex_none(), action, None, None).focus_on_click());
    let mut result = div().child(row);
    if view.settings_picker == Some(SettingsPicker::Compression) {
        if let Some(bounds) = view.archive_format_bounds {
            if popup::supported(window, cx) {
                popup::show(
                    "default-archive-formats",
                    popup::PopupAnchor::element(bounds),
                    handle,
                    window,
                    cx,
                    |view| {
                        view.settings_open()
                            && view.settings_picker == Some(SettingsPicker::Compression)
                            && view.archive_format_bounds.is_some()
                    },
                    |view, _, cx| choices(view, cx.entity(), cx),
                    |view, _, cx| {
                        view.archive_format_bounds = None;
                        cx.notify();
                    },
                );
                return result.into_any_element();
            }
            let (dismiss, shut) = (handle.clone(), handle.clone());
            let shut = std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
                shut.update(cx, |view, cx| {
                    view.archive_format_bounds = None;
                    cx.notify();
                })
            });
            // A click anywhere else closes it; the button's own click toggles it.
            let list =
                div()
                    .child(choices(view, handle, cx))
                    .on_mouse_down_out(move |event, _, cx| {
                        if bounds.contains(&event.position) {
                            return;
                        }
                        dismiss.update(cx, |view, cx| {
                            view.archive_format_bounds = None;
                            cx.notify();
                        });
                    });
            result = result.child(deferred(
                anchored()
                    .position(crate::components::select_menu::list_origin(bounds))
                    .snap_to_window()
                    .child(popup::keyboard::integrated(
                        "default-archive-formats",
                        shut,
                        list,
                    )),
            ));
        }
    }
    result.into_any_element()
}
