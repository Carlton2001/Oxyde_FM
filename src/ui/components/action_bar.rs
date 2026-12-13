//! The actions bar below a pane's navigation bar: its context menus as a row of icon
//! buttons, greyed where they have no effect. It scrolls sideways when the pane is
//! narrower, fading its clipped ends as the path does.
use crate::ui::app::action_bar::{BarEntry, Button, Dropdown, Opens};
use crate::ui::app::OxydeApp;
use crate::ui::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::ui::elements::{bar_button, separator};
use crate::ui::style::NAV_BAR_HEIGHT;
use crate::ui::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;
use std::{cell::Cell, rc::Rc};

/// The chevron of a button opening a menu.
const CHEVRON: Rems = rems(0.75);
/// The cell beside Copy opening its submenu.
const SPLIT_CELL: Rems = rems(1.0);

pub(crate) fn render_action_bar(
    view: &OxydeApp,
    pane_id: &str,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let Some(bar) = view.action_bars.get(pane_id) else {
        return div().into_any_element();
    };
    let theme = *cx.theme();
    let scroll = bar.scroll.clone();
    let children: Vec<AnyElement> = bar
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| match entry {
            BarEntry::Separator => separator::vertical(theme.border).into_any_element(),
            BarEntry::Button(button) => render_button(view, pane_id, index, button, &handle, theme),
        })
        .collect();
    let last = children.len().checked_sub(1);
    let wheel_scroll = scroll.clone();
    let wheel_handle = handle.clone();
    div()
        .h(NAV_BAR_HEIGHT)
        .flex_none()
        .w_full()
        .relative()
        .flex()
        .text_size(rems(0.8125))
        .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
        .bg(theme.surface)
        .border_b(rems(0.0625))
        .border_color(theme.border)
        .child(
            div()
                .id(SharedString::from(format!("action-bar-{pane_id}")))
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .overflow_x_scroll()
                .track_scroll(&scroll)
                .on_scroll(move |event, window, cx| {
                    // The wheel scrolls sideways, as on the path.
                    let delta = event.delta.pixel_delta(window.line_height());
                    let amount = if delta.y.abs() > delta.x.abs() {
                        delta.y
                    } else {
                        delta.x
                    };
                    let max = wheel_scroll.max_offset().x;
                    if max > px(0.0) && amount != px(0.0) {
                        let offset = wheel_scroll.offset();
                        let x = (offset.x + amount * 1.5).clamp(-max, px(0.0));
                        wheel_scroll.set_offset(point(x, offset.y));
                        wheel_handle.update(cx, |_, cx| cx.notify());
                    }
                    cx.stop_propagation();
                })
                .children(children),
        )
        .child(crate::ui::components::top_bar::breadcrumb_fades::render(
            scroll,
            last,
            theme.surface,
        ))
        .into_any_element()
}

fn render_button(
    view: &OxydeApp,
    pane_id: &str,
    index: usize,
    button: &Button,
    handle: &Entity<OxydeApp>,
    theme: OxydeTheme,
) -> AnyElement {
    let enabled = button.item.is_some();
    let owner = SharedString::from(format!("action-bar-{pane_id}-{index}"));
    let open = view.menu_owned_by(&owner);
    let color = if !enabled {
        theme.icon_disabled
    } else if button.destructive {
        theme.error
    } else {
        bar_button::icon_color(true, open, theme)
    };
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let measure = canvas(
        {
            let bounds = bounds.clone();
            move |rect, _, _| bounds.set(rect)
        },
        |_, _, _, _| {},
    )
    .absolute()
    .left_0()
    .top_0()
    .size_full();
    let cell = bar_button::cell(
        SharedString::from(format!("action-bar-button-{index}")),
        NAV_BAR_HEIGHT,
    )
    .relative()
    .child(measure);
    let cell = if button.delete && enabled {
        cell.fixed_tooltip(Tooltip::for_delete(handle.clone(), pane_id.to_owned()))
    } else {
        cell.fixed_tooltip(Tooltip::with_shortcut(
            button.label.clone(),
            button.shortcut.clone(),
        ))
    };
    let cell = bar_button::fill(cell, enabled, open && button.opens != Opens::Split, theme)
        .child(bar_button::icon(button.icon, color));
    let Some(item) = button.item.clone() else {
        // Greyed, in the shape it takes when it acts.
        return match button.opens {
            Opens::Action if button.labelled => labelled(cell, &button.label, color),
            Opens::Action => cell.into_any_element(),
            Opens::Menu(_) => with_chevron(cell, color).into_any_element(),
            Opens::Split => div()
                .flex()
                .h_full()
                .child(cell)
                .child(split_chevron(index, color))
                .into_any_element(),
        };
    };
    let pane = pane_id.to_owned();
    match button.opens {
        Opens::Action => {
            let h = handle.clone();
            let cell = cell.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                h.update(cx, |this, cx| {
                    this.activate_pane(&pane, cx);
                    this.context_menus.clear();
                });
                (item.on_click)(window, cx);
                h.update(cx, |_, cx| cx.notify());
            });
            if button.labelled {
                labelled(cell, &button.label, color)
            } else {
                cell.into_any_element()
            }
        }
        Opens::Menu(dropdown) => with_chevron(cell, color)
            .on_mouse_down(
                MouseButton::Left,
                open_menu(handle, pane, button, dropdown, owner, bounds),
            )
            .into_any_element(),
        Opens::Split => {
            let h = handle.clone();
            let action = item.clone();
            let action_pane = pane.clone();
            let cell = cell.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                h.update(cx, |this, cx| {
                    this.activate_pane(&action_pane, cx);
                    this.context_menus.clear();
                });
                (action.on_click)(window, cx);
                h.update(cx, |_, cx| cx.notify());
            });
            let chevron = bar_button::fill(split_chevron(index, color), true, open, theme)
                .on_mouse_down(
                    MouseButton::Left,
                    open_menu(handle, pane, button, Dropdown::Submenu, owner, bounds),
                );
            div()
                .flex()
                .h_full()
                .child(cell)
                .child(chevron)
                .into_any_element()
        }
    }
}

/// Opens the button's menu under it, or closes it when open.
fn open_menu(
    handle: &Entity<OxydeApp>,
    pane: String,
    button: &Button,
    dropdown: Dropdown,
    owner: SharedString,
    bounds: Rc<Cell<Bounds<Pixels>>>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let h = handle.clone();
    let button = button.clone();
    move |_, _, cx| {
        let position = crate::ui::components::select_menu::list_origin(bounds.get());
        let own = h.update(cx, |this, cx| {
            this.open_action_bar_menu(&pane, &button, dropdown, owner.clone(), position, cx)
        });
        // An entry's own submenu opens through it, outside the update above.
        let hover = button.item.as_ref().and_then(|item| item.on_hover.clone());
        if let (true, Some(hover)) = (own, hover) {
            hover(position, false, cx);
            h.update(cx, |this, cx| {
                this.mark_menu_owner(owner.clone());
                cx.notify();
            });
        }
    }
}

/// A button opening a menu: its icon, then a chevron.
fn with_chevron(cell: Stateful<Div>, color: Hsla) -> Stateful<Div> {
    bar_button::labelled(cell, rems(0.125)).child(
        svg()
            .path("icons/chevron-down.svg")
            .size(CHEVRON)
            .flex_none()
            .text_color(color),
    )
}

/// The narrow cell beside Copy opening its submenu.
fn split_chevron(index: usize, color: Hsla) -> Stateful<Div> {
    bar_button::cell(
        SharedString::from(format!("action-bar-split-{index}")),
        SPLIT_CELL,
    )
    .child(
        svg()
            .path("icons/chevron-down.svg")
            .size(CHEVRON)
            .flex_none()
            .text_color(color),
    )
}

/// The whole bin's actions, with their label, as the navigation bar showed them.
fn labelled(cell: Stateful<Div>, label: &SharedString, color: Hsla) -> AnyElement {
    bar_button::labelled(cell, rems(0.375))
        .text_color(color)
        .child(label.clone())
        .into_any_element()
}
