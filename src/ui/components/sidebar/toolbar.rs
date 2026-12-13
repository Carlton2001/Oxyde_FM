use crate::ui::app::OxydeApp;
use crate::ui::components::tooltip::Tooltip;
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;

fn sidebar_button(
    id: String,
    label: SharedString,
    icon: Option<&'static str>,
    text: Option<String>,
    theme: OxydeTheme,
    enabled: bool,
    scale: f32,
    action: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    sidebar_button_with_tooltip(
        id,
        Tooltip::text(label),
        icon,
        text,
        theme,
        enabled,
        false,
        scale,
        action,
    )
}

fn sidebar_button_with_tooltip(
    id: String,
    tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    icon: Option<&'static str>,
    text: Option<String>,
    theme: OxydeTheme,
    enabled: bool,
    active: bool,
    scale: f32,
    action: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    use crate::ui::components::tooltip::NativeTooltipExt;
    button_cell(id, icon, text, theme, enabled, active, scale, action).fixed_tooltip(tooltip)
}

/// A rail entry: its tooltip, centered below it, shares one session with the
/// other entries, so moving between them keeps it open as in the expanded tree.
pub(super) fn rail_button(
    owner: Entity<OxydeApp>,
    id: String,
    tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    icon: Option<&'static str>,
    text: Option<String>,
    theme: OxydeTheme,
    active: bool,
    scale: f32,
    action: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    cx: &mut App,
) -> Stateful<Div> {
    use crate::ui::components::tooltip::hover::{HoverRegion, SharedTooltipExt};
    let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
    let measured = bounds.clone();
    button_cell(id.clone(), icon, text, theme, true, active, scale, action)
        .shared_tooltip(
            owner,
            HoverRegion::Rail,
            id,
            cx,
            Tooltip::anchored(tooltip, bounds),
        )
        .child(
            canvas(move |rect, _, _| measured.set(rect), |_, _, _, _| {})
                .absolute()
                .left_0()
                .top_0()
                .size_full(),
        )
}

/// The rail's button of the pinned folders or of the favorites: no tooltip, its menu
/// names the list.
pub(super) fn list_cell(
    id: String,
    icon: &'static str,
    theme: OxydeTheme,
    scale: f32,
    action: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    button_cell(id, Some(icon), None, theme, true, false, scale, action)
}

fn button_cell(
    id: String,
    icon: Option<&'static str>,
    text: Option<String>,
    theme: OxydeTheme,
    enabled: bool,
    active: bool,
    scale: f32,
    action: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    use crate::ui::elements::bar_button;
    // A full-height cell of the toolbar, as the navigation bar's buttons; the rail
    // stretches it across its width. Both follow the actions bar's size.
    bar_button::fill(
        bar_button::cell(id, super::rail_width(scale)),
        enabled,
        active,
        theme,
    )
    .text_color(bar_button::icon_color(enabled, active, theme))
    .when(enabled, |d| d.on_mouse_down(MouseButton::Left, action))
    .when_some(icon, |d, path| {
        d.child(
            bar_button::icon(path, bar_button::icon_color(enabled, active, theme))
                .size(rems(scale)),
        )
    })
    .when_some(text, |d, text| d.child(text))
}

pub(super) fn sidebar_toolbar(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    scrolled: bool,
    cx: &mut Context<OxydeApp>,
) -> Div {
    let theme = *cx.theme();
    // As high as the actions bar beside it.
    let scale = view.action_bar_scale();
    let mut toolbar = div()
        .h(super::rail_width(scale))
        .flex_none()
        .flex()
        .items_center()
        // In the rail, the toggle spans its width as the entries below.
        .when(view.sidebar_collapsed, |d| d.justify_center());
    if !view.sidebar_collapsed {
        let h = handle.clone();
        toolbar = toolbar.child(sidebar_button(
            "sidebar-collapse-all".into(),
            cx.i18n().text(Message::SidebarCollapseAll),
            Some("icons/chevrons-up.svg"),
            None,
            theme,
            view.places
                .drives
                .iter()
                .any(|drive| view.state.expanded_paths.contains(&drive.path)),
            scale,
            move |_, _, cx| {
                h.update(cx, |this, cx| {
                    this.sidebar_follow_task = None;
                    this.state.expanded_paths.clear();
                    this.refresh_sidebars();
                    this.reconcile_watchers(cx);
                    cx.notify();
                });
            },
        ));
        let h = handle.clone();
        toolbar = toolbar
            .child(sidebar_button(
                "sidebar-top".into(),
                cx.i18n().text(Message::SidebarScrollTop),
                Some("icons/arrow-up-to-line.svg"),
                None,
                theme,
                scrolled,
                scale,
                move |_, _, cx| {
                    h.update(cx, |this, cx| {
                        let mut scroll = this.sidebar_scroll.0.borrow_mut();
                        // Reset the actual offset, even when the first row is already visible.
                        scroll.deferred_scroll_to_item = None;
                        let offset = scroll.base_handle.offset();
                        scroll.base_handle.set_offset(point(offset.x, px(0.0)));
                        cx.notify();
                    });
                },
            ))
            .child(div().flex_1());
    }
    toolbar.child(
        sidebar_button(
            "sidebar-toggle".into(),
            cx.i18n().text(if view.sidebar_collapsed {
                Message::SidebarExpand
            } else {
                Message::SidebarCollapse
            }),
            Some("icons/panel-left.svg"),
            None,
            theme,
            true,
            scale,
            move |_, _, cx| {
                handle.update(cx, |this, cx| this.toggle_sidebar_panel(cx));
            },
        )
        .when(view.sidebar_collapsed, |button| button.w_full()),
    )
}
