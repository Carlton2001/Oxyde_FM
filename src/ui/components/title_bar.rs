use crate::ui::app::OxydeApp;
use crate::ui::components::client_decorations::ClientDecorationsExt;
use crate::ui::components::tooltip::NativeTooltipExt;
use crate::ui::components::tooltip::Tooltip;
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::scale::rem_pixels;
use crate::ui::shortcuts::Command;
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

pub const TITLEBAR_H: Rems = rems(2.25);
pub fn titlebar_h() -> f32 {
    rem_pixels(TITLEBAR_H).as_f32()
}

pub fn render_title_bar(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &Window,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let content_opacity = crate::ui::components::backdrop::content_opacity(window, cx);
    let muted = crate::ui::components::backdrop::muted_title(window, cx);
    let theme = *cx.theme();

    let btn_hover_bg: Hsla = theme.control_hover;
    let icon_color: Hsla = theme.text;

    let action_button = |id: &'static str, icon: &'static str, label: Message, active: bool| {
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let measured = bounds.clone();
        div()
            .id(id)
            .w(rems(2.25))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .relative()
            // An active toggle keeps its selected fill and accent icon while hovered.
            .when(active, |d| d.bg(theme.selected))
            .when(!active, |d| d.hover(move |s| s.bg(btn_hover_bg)))
            .native_tooltip(Tooltip::anchored(
                Tooltip::with_shortcut(
                    cx.i18n().text(label),
                    match label {
                        Message::Refresh => Some(Command::Refresh.labels(cx.i18n()).into()),
                        Message::NewPanel => Some(Command::SplitPanel.label(cx.i18n()).into()),
                        Message::SettingsTitle => Some(Command::Settings.label(cx.i18n()).into()),
                        Message::ViewerOpen | Message::ViewerClose => {
                            Some(Command::Viewer.label(cx.i18n()).into())
                        }
                        _ => None,
                    },
                ),
                bounds,
            ))
            .child(
                canvas(move |rect, _, _| measured.set(rect), |_, _, _, _| {})
                    .absolute()
                    .left_0()
                    .top_0()
                    .size_full(),
            )
            .child(svg().path(icon).size_4().text_color(if active {
                theme.accent
            } else {
                icon_color
            }))
    };
    let refresh_handle = handle.clone();
    let refresh = action_button(
        "title-refresh",
        "icons/refresh-cw.svg",
        Message::Refresh,
        false,
    )
    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
        refresh_handle.update(cx, |view, cx| view.refresh_all(cx));
    });
    let panel_handle = handle.clone();
    let new_panel = action_button(
        "title-new-panel",
        "icons/columns-2.svg",
        Message::NewPanel,
        false,
    )
    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
        panel_handle.update(cx, |view, cx| view.add_panel_right(cx));
    });
    let viewer_handle = handle.clone();
    let viewer_label = if view.viewer_open() {
        Message::ViewerClose
    } else {
        Message::ViewerOpen
    };
    let viewer = action_button(
        "title-viewer",
        "icons/eye.svg",
        viewer_label,
        view.viewer_open(),
    )
    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
        viewer_handle.update(cx, |view, cx| view.toggle_viewer(cx));
    });
    let settings_handle = handle.clone();
    let settings = action_button(
        "title-settings",
        "icons/settings.svg",
        Message::SettingsTitle,
        view.settings_open(),
    )
    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
        settings_handle.update(cx, |view, cx| view.toggle_settings(window, cx));
    });
    let tools_handle = handle.clone();
    let tools_measure_handle = handle.clone();
    let tools = action_button("title-tools", "icons/wrench.svg", Message::Tools, false)
        .w_auto()
        .px(rems(0.5))
        .gap(rems(0.125))
        .child(crate::ui::elements::button::menu_chevron(
            false,
            theme.text_muted,
        ))
        .relative()
        .child(
            canvas(
                |bounds, _, _| bounds,
                move |_, bounds, _, cx| {
                    tools_measure_handle
                        .update(cx, |view, _| view.tools_button_bounds = Some(bounds));
                },
            )
            .absolute()
            .left_0()
            .top_0()
            .size_full(),
        )
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            tools_handle.update(cx, |view, cx| {
                if view.close_menu_owned_by("title-tools", cx) {
                    return;
                }
                let Some(bounds) = view.tools_button_bounds else {
                    return;
                };
                use crate::ui::app::{ContextMenuContent, ContextMenuInstance};
                use crate::ui::components::dropdown::DropdownItem;
                let items = [
                    Message::ToolSearch,
                    Message::ToolDuplicates,
                    Message::BatchRename,
                ]
                .into_iter()
                .map(|message| {
                    let search_handle = tools_handle.clone();
                    let mut item = DropdownItem::new(
                        cx.i18n().text(message).to_string(),
                        move |window, cx| {
                            if message == Message::BatchRename {
                                search_handle
                                    .update(cx, |view, cx| view.open_batch_rename(window, cx));
                            }
                            if message == Message::ToolDuplicates {
                                search_handle
                                    .update(cx, |view, cx| view.open_duplicates(window, cx));
                            }
                            if message == Message::ToolSearch {
                                search_handle
                                    .update(cx, |view, cx| view.open_advanced_search(window, cx));
                            }
                        },
                    );
                    if message == Message::ToolSearch {
                        item.icon = Some(crate::ui::components::dropdown::IconName::ScanSearch);
                    }
                    if message == Message::BatchRename {
                        item.icon = Some(crate::ui::components::dropdown::IconName::Pencil);
                    }
                    if message == Message::ToolDuplicates {
                        item.icon = Some(crate::ui::components::dropdown::IconName::Files);
                    }
                    item
                })
                .collect();
                view.close_settings_list();
                view.context_menus.clear();
                view.context_menus.push(ContextMenuInstance {
                    shortcuts: false,
                    native_bounds: None,
                    position: point(bounds.right(), bounds.bottom()),
                    content: ContextMenuContent::Items(items),
                    scroll_handle: UniformListScrollHandle::new(),
                    width: px(0.0),
                    open_left: true,
                    hovered_item: None,
                    native_request_id: None,
                    open_up: false,
                });
                view.mark_menu_owner("title-tools");
                cx.notify();
            });
        });

    // ── Draggable area, led by the logo, which is not a button ─────────────
    let drag_area = div()
        .id("titlebar-drag-area")
        .flex_1()
        .h_full()
        .flex()
        .items_center()
        .window_control_area(WindowControlArea::Drag)
        .client_drag_area()
        .on_mouse_down(MouseButton::Middle, |_, window, _| {
            window.minimize_window();
        })
        .child(
            div()
                .h_full()
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .flex_none()
                .child(
                    img("icons/logo_title.png")
                        .w(rems(1.25))
                        .h(rems(1.25))
                        .flex_none(),
                )
                .child(
                    div()
                        .text_size(rems(0.8125))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if muted { theme.text_muted } else { theme.text })
                        .child("Oxyde"),
                ),
        );

    // ── Assemble ─────────────────────────────────────────────────────────────
    let corners = crate::ui::components::client_decorations::inner_corners(window);
    let is_maximized = window.is_maximized();
    let close_handle = handle.clone();
    let on_close: crate::ui::components::window_controls::OnClose =
        std::rc::Rc::new(move |window, cx| {
            crate::ui::app::main_windows::lifecycle::close(
                &close_handle,
                "title bar close button",
                window,
                cx,
            );
        });
    use crate::ui::components::window_controls::{render as window_controls, Side};
    use crate::ui::elements::separator::vertical as separator;
    crate::ui::components::client_decorations::round(
        div(),
        corners,
        crate::ui::components::client_decorations::TOP,
    )
    .id("title-bar")
    .w_full()
    .h(px(titlebar_h()))
    .flex()
    .flex_none()
    .items_center()
    .bg(theme.surface)
    .border_b(rems(0.0625))
    .border_color(theme.border)
    .child(
        div()
            .size_full()
            .flex()
            .items_center()
            .opacity(content_opacity)
            .child(window_controls(
                Side::Left,
                is_maximized,
                true,
                corners.top_left,
                muted,
                cx,
                on_close.clone(),
            ))
            .child(drag_area)
            .child(refresh)
            .child(separator(theme.border))
            .child(new_panel)
            .child(viewer)
            .child(settings)
            .child(separator(theme.border))
            .child(tools)
            .child(crate::ui::components::operations::render_operations_footer(
                view,
                handle.clone(),
                cx,
            ))
            .child(div().w(rems(0.5)).h_full().flex_none())
            .child(window_controls(
                Side::Right,
                is_maximized,
                true,
                corners.top_right,
                muted,
                cx,
                on_close,
            )),
    )
}
