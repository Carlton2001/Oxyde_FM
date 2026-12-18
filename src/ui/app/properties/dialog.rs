use super::super::{Coller, Copier, Couper, Ouvrir, Renommer, Supprimer};
use super::{
    general, permissions, property_presentation, shortcut, tabs, PropertiesTab, PropertiesWindow,
};
use crate::ui::components::dialog;
use crate::ui::elements::button::ButtonVariant;
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::FluentBuilder;
use gpui::*;

pub(crate) fn render(
    view: &PropertiesWindow,
    handle: Entity<PropertiesWindow>,
    window: &mut Window,
    cx: &mut Context<PropertiesWindow>,
) -> impl IntoElement {
    let dialog = view.properties_dialog.as_ref().unwrap();
    let theme = *cx.theme();
    let height_limit = crate::ui::components::tool_window::content_height_limit(window, cx);
    let presentation = dialog.properties.as_ref().map(property_presentation);
    let has_file_system = dialog
        .drive
        .as_ref()
        .is_some_and(|drive| drive.file_system.is_some());
    let label_width =
        general::label_width(presentation.as_ref(), has_file_system, theme, window, cx);
    let compact = window.viewport_size().width < rems(28.0).to_pixels(window.rem_size());
    let mut body = div().flex().flex_col().gap(rems(0.375));
    if let Some(edit) = dialog
        .permissions
        .as_ref()
        .filter(|_| dialog.tab == PropertiesTab::Permissions)
    {
        body = permissions::render(
            body,
            dialog,
            edit,
            view.owner.upgrade(),
            &handle,
            compact,
            theme,
            cx,
        );
    } else if let Some(drive) = dialog.drive.as_ref().filter(|_| dialog.unmounted) {
        body = general::render_unmounted(body, drive, label_width, compact, theme, cx);
    } else if dialog.paths.len() > 1 {
        body = super::selection::render(dialog, label_width, compact, theme, cx);
    } else if let Some(p) = dialog
        .properties
        .as_ref()
        .filter(|_| dialog.tab == PropertiesTab::General)
    {
        body = general::render(
            body,
            view,
            p,
            presentation.as_ref().unwrap(),
            label_width,
            compact,
            theme,
            cx,
        );
    } else if dialog.tab == PropertiesTab::Shortcut {
        body = shortcut::fields(body, dialog, &handle, compact, theme, cx);
    } else if dialog.error.is_none() {
        body = body.child(cx.i18n().text(Message::PropertiesLoading));
    }
    let has_shortcut = dialog
        .properties
        .as_ref()
        .is_some_and(|properties| properties.shortcut.is_some());
    let has_permissions = dialog.permissions.is_some();
    let property_tabs = tabs::render(dialog, &handle, has_shortcut, has_permissions, theme, cx);
    if dialog.saving {
        body = body.child(cx.i18n().text(Message::ShortcutSaving));
    }
    if let Some(error) = dialog.validation_error {
        body = body.child(div().text_color(theme.error).child(cx.i18n().text(error)));
    }
    body = shortcut::run_menu(body, dialog, &handle, theme, window, cx);
    if let Some(error) = &dialog.error {
        body = body.child(
            div()
                .text_color(theme.error)
                .child(cx.i18n().text(Message::OperationFailed))
                .child(error.clone()),
        );
    }
    if let Some(tabs) = property_tabs {
        body = div()
            .flex()
            .flex_col()
            .child(tabs)
            .child(div().px(rems(1.25)).py(rems(1.25)).child(body));
    }
    let keyboard = handle.clone();
    let cancel = handle.clone();
    let ok = handle.clone();
    let system = handle.clone();
    let title_close = handle;
    let body = crate::ui::components::scroll_area::scroll_area(
        "properties-body-scroll-state",
        div(),
        div()
            .id("properties-body")
            .when(!has_shortcut && !has_permissions, |body| {
                body.px(rems(1.25)).py(rems(1.25))
            })
            .child(body),
        false,
        window,
        cx,
    );
    div()
        .absolute()
        .inset_0()
        .track_focus(&dialog.focus)
        .on_key_down(move |event, window, cx| {
            let keystroke = &event.keystroke;
            let m = keystroke.modifiers;
            let tab_key = matches!(keystroke.key.as_str(), "tab" | "pageup" | "pagedown");
            let handled = keyboard.update(cx, |this, cx| {
                let Some(dialog) = this.properties_dialog.as_mut() else {
                    return false;
                };
                // Ctrl+Tab and Ctrl+Page Up/Down change tabs from anywhere, as in GTK.
                if m.control && !m.alt && tab_key {
                    let forward =
                        keystroke.key == "pagedown" || (keystroke.key == "tab" && !m.shift);
                    this.step_properties_tab(forward, window, cx);
                    return true;
                }
                if dialog.tabs_focus.is_focused(window)
                    && !m.modified()
                    && matches!(keystroke.key.as_str(), "left" | "right")
                {
                    this.step_properties_tab(keystroke.key == "right", window, cx);
                    return true;
                }
                if dialog.tab == PropertiesTab::Permissions && !dialog.saving {
                    if let Some(edit) = dialog.permissions.as_mut() {
                        if edit.key(keystroke, window, cx) {
                            cx.notify();
                            return true;
                        }
                    }
                }
                false
            });
            if handled {
                cx.stop_propagation();
                return;
            }
            keyboard.update(cx, |this, cx| match event.keystroke.key.as_str() {
                "escape" => {
                    if !this.context_menus.is_empty() {
                        this.context_menus.clear();
                        cx.notify();
                        return;
                    }
                    if let Some(dialog) = &mut this.properties_dialog {
                        if dialog.run_menu.take().is_some()
                            || dialog
                                .permissions
                                .as_mut()
                                .is_some_and(|edit| edit.menu.take().is_some())
                        {
                            cx.notify();
                            return;
                        }
                    }
                    this.close_file_properties(window, cx);
                }
                "enter" | "space"
                    if this
                        .properties_dialog
                        .as_ref()
                        .is_some_and(|dialog| dialog.run_focus.is_focused(window)) =>
                {
                    if let Some(dialog) = &mut this.properties_dialog {
                        if dialog.run_menu.take().is_none() {
                            dialog.run_menu = dialog
                                .run_bounds
                                .map(|bounds| point(bounds.left(), bounds.bottom()));
                        }
                        cx.notify();
                    }
                }
                "up" | "down"
                    if this
                        .properties_dialog
                        .as_ref()
                        .is_some_and(|dialog| dialog.run_menu.is_some()) =>
                {
                    if let Some(dialog) = &mut this.properties_dialog {
                        let modes = [1, 3, 7];
                        let index = modes
                            .iter()
                            .position(|mode| *mode == dialog.run_window)
                            .unwrap_or(0);
                        dialog.run_window =
                            modes[(index + if event.keystroke.key == "up" { 2 } else { 1 }) % 3];
                        cx.notify();
                    }
                }
                // A focused footer button handles its own keys; elsewhere Enter applies.
                "enter" => this.accept_properties(window, cx),
                "tab" => {
                    if let Some(dialog) = &this.properties_dialog {
                        let order = focus_order(dialog, cx);
                        crate::ui::components::dialog::cycle(
                            &order,
                            event.keystroke.modifiers.shift,
                            window,
                            cx,
                        );
                    }
                }
                _ => {}
            });
            cx.stop_propagation();
        })
        .on_action(|_: &Supprimer, _, cx| cx.stop_propagation())
        .on_action(|_: &Ouvrir, _, cx| cx.stop_propagation())
        .on_action(|_: &Renommer, _, cx| cx.stop_propagation())
        .on_action(|_: &Couper, _, cx| cx.stop_propagation())
        .on_action(|_: &Copier, _, cx| cx.stop_propagation())
        .on_action(|_: &Coller, _, cx| cx.stop_propagation())
        .child(
            div()
                .relative()
                .w_full()
                .max_h(height_limit)
                .flex()
                .flex_col()
                .child(crate::ui::components::tool_window::header(
                    "icons/sliders-horizontal.svg",
                    cx.i18n().text(Message::Properties),
                    window,
                    false,
                    cx,
                    move |window, cx| {
                        title_close.update(cx, |this, cx| this.close_file_properties(window, cx))
                    },
                ))
                .child(body)
                .child(
                    dialog::button_row(
                        crate::ui::components::tool_window::footer(cx),
                        cfg!(target_os = "windows")
                            .then(|| dialog.system_focus.clone())
                            .into_iter()
                            .chain([dialog.cancel_focus.clone(), dialog.ok_focus.clone()])
                            .collect(),
                    )
                    // Linux has no system Properties dialog; xdg-open would just open the item.
                    .when(cfg!(target_os = "windows"), |footer| {
                        footer.child(
                            dialog::button(
                                "properties-system",
                                cx.i18n().text(Message::PropertiesSystem),
                                ButtonVariant::Secondary,
                            )
                            .icon("icons/wrench.svg")
                            .focus(&dialog.system_focus)
                            .on_press(move |window, cx| {
                                system
                                    .update(cx, |this, cx| this.system_file_properties(window, cx));
                            }),
                        )
                    })
                    .child(
                        dialog::button(
                            "properties-cancel",
                            cx.i18n().text(Message::Cancel),
                            ButtonVariant::Secondary,
                        )
                        .focus(&dialog.cancel_focus)
                        .on_press(move |window, cx| {
                            cancel.update(cx, |this, cx| this.close_file_properties(window, cx));
                        }),
                    )
                    .child(
                        dialog::button(
                            "properties-ok",
                            cx.i18n().text(Message::TrashSettingsOk),
                            ButtonVariant::Primary,
                        )
                        .focus(&dialog.ok_focus)
                        .on_press(move |window, cx| {
                            ok.update(cx, |this, cx| this.accept_properties(window, cx));
                        }),
                    ),
                )
                .child(
                    canvas(
                        |bounds, _, _| bounds,
                        |_, bounds, window, cx| {
                            crate::ui::components::tool_window::fit_content_height(
                                bounds.size.height,
                                window,
                                cx,
                            );
                        },
                    )
                    .absolute()
                    .size_full(),
                ),
        )
        .when(dialog.saving, |root| {
            root.child(
                div()
                    .absolute()
                    .inset_0()
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation()),
            )
        })
}

/// The Tab order: the tabs, the tab's controls, then the footer's buttons from left to right.
fn focus_order(dialog: &super::PropertiesDialog, cx: &App) -> Vec<FocusHandle> {
    let mut order = Vec::new();
    let has_tabs = dialog.permissions.is_some()
        || dialog
            .properties
            .as_ref()
            .is_some_and(|properties| properties.shortcut.is_some());
    if has_tabs {
        order.push(dialog.tabs_focus.clone());
    }
    if let Some(edit) = dialog
        .permissions
        .as_ref()
        .filter(|_| dialog.tab == PropertiesTab::Permissions)
    {
        order.extend(edit.focus_order());
    }
    if dialog.tab == PropertiesTab::Shortcut {
        order.extend(
            dialog
                .shortcut_inputs
                .iter()
                .map(|input| input.read(cx).focus_handle.clone()),
        );
        order.push(dialog.run_focus.clone());
    }
    if cfg!(target_os = "windows") {
        order.push(dialog.system_focus.clone());
    }
    order.push(dialog.cancel_focus.clone());
    order.push(dialog.ok_focus.clone());
    order
}
