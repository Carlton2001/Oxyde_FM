//! The actions bar above the panes: the active pane's context menus as a row of icon
//! buttons, greyed where they have no effect. It scrolls sideways when the window is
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
/// The cell beside Copy and Paste opening their menu.
const SPLIT_CELL: Rems = rems(1.0);
/// The navigation bar's text size, kept at every size: labels match the rest of the chrome.
const TEXT: Rems = rems(0.8125);

/// `measure` of the small bar, at the chosen size: every measure scales alike, so the
/// larger bars keep the small one's proportions.
fn sized(measure: Rems, scale: f32) -> Rems {
    rems(measure.0 * scale)
}

pub(crate) fn render_action_bar(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let bar = &view.action_bar;
    let pane_id = view.state.active_pane_id.as_str();
    let theme = *cx.theme();
    let scale = view.action_bar_size().scale();
    let scroll = bar.scroll.clone();
    let children: Vec<AnyElement> = bar
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| match entry {
            BarEntry::Separator => separator::vertical(theme.border)
                .h(sized(rems(1.0), scale))
                .mx(sized(rems(0.5), scale))
                .into_any_element(),
            BarEntry::Button(button) => {
                render_button(view, pane_id, index, button, &handle, theme, scale)
            }
        })
        .collect();
    let last = children.len().checked_sub(1);
    let wheel_scroll = scroll.clone();
    let wheel_handle = handle.clone();
    div()
        .h(sized(NAV_BAR_HEIGHT, scale))
        .flex_none()
        .w_full()
        .relative()
        .flex()
        .text_size(TEXT)
        .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
        .bg(theme.surface)
        .border_b(rems(0.0625))
        .border_color(theme.border)
        .child(
            div()
                .id("action-bar")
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
    scale: f32,
) -> AnyElement {
    let enabled = button.acts();
    let owner = SharedString::from(format!("action-bar-{pane_id}-{index}"));
    let open = view.menu_owned_by(&owner);
    let split = matches!(button.opens, Opens::Split(_));
    let color = if !enabled {
        theme.icon_disabled
    } else if button.destructive {
        theme.error
    } else {
        bar_button::icon_color(true, open && !split, theme)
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
        sized(NAV_BAR_HEIGHT, scale),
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
    let cell = bar_button::fill(cell, enabled, open && !split, theme)
        .child(bar_button::icon(button.icon, color).size(sized(rems(1.0), scale)));
    let pane = pane_id.to_owned();
    match button.opens {
        Opens::Action => run_on_press(cell, handle, pane, button).into_any_element(),
        Opens::Menu(dropdown) => {
            let cell = if button.labelled {
                bar_button::labelled(cell, sized(rems(0.375), scale))
                    .px(sized(rems(0.5), scale))
                    .text_color(color)
                    .child(button.label.clone())
                    .child(chevron(color, scale))
            } else {
                bar_button::labelled(cell, sized(rems(0.125), scale))
                    .px(sized(rems(0.5), scale))
                    .child(chevron(color, scale))
            };
            cell.when(enabled, |cell| {
                cell.on_mouse_down(
                    MouseButton::Left,
                    open_menu(handle, pane, button, dropdown, owner, bounds),
                )
            })
            .into_any_element()
        }
        Opens::Split(dropdown) => {
            let chevron_acts = button.chevron_acts();
            let chevron_color = bar_button::icon_color(chevron_acts, open, theme);
            let side = bar_button::fill(
                bar_button::cell(
                    SharedString::from(format!("action-bar-split-{index}")),
                    sized(SPLIT_CELL, scale),
                )
                .child(chevron(chevron_color, scale)),
                chevron_acts,
                open,
                theme,
            )
            .when(chevron_acts, |side| {
                side.on_mouse_down(
                    MouseButton::Left,
                    open_menu(handle, pane.clone(), button, dropdown, owner, bounds),
                )
            });
            div()
                .flex()
                .h_full()
                .child(run_on_press(cell, handle, pane, button))
                .child(side)
                .into_any_element()
        }
    }
}

/// Runs the button's entry on a press, for the pane it stands for.
fn run_on_press(
    cell: Stateful<Div>,
    handle: &Entity<OxydeApp>,
    pane: String,
    button: &Button,
) -> Stateful<Div> {
    let Some(item) = button.item.clone() else {
        return cell;
    };
    let h = handle.clone();
    cell.on_mouse_down(MouseButton::Left, move |_, window, cx| {
        h.update(cx, |this, cx| {
            this.activate_pane(&pane, cx);
            this.context_menus.clear();
        });
        (item.on_click)(window, cx);
        h.update(cx, |_, cx| cx.notify());
    })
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

/// The chevron of a button opening a menu.
fn chevron(color: Hsla, scale: f32) -> Svg {
    svg()
        .path("icons/chevron-down.svg")
        .size(sized(CHEVRON, scale))
        .flex_none()
        .text_color(color)
}
