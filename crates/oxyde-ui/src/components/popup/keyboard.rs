//! Keyboard actions belong to the displayed rows, never to copied business state.
use gpui::{prelude::*, *};
use std::collections::HashMap;
use std::rc::Rc;

pub(crate) type Action = Rc<dyn Fn(&mut Window, &mut App)>;
/// Left (`false`) and Right (`true`) on a row holding a value, such as a stepper.
pub(crate) type Adjust = Rc<dyn Fn(bool, &mut Window, &mut App)>;
/// P on a row whose entry can move to another menu, and where the row was drawn: the key
/// also acts on the row under the pointer, which shows the pin.
type Pin = (
    Rc<dyn Fn(&mut App)>,
    Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
);
struct Row {
    action: Action,
    submenu: Option<Action>,
    adjust: Option<Adjust>,
    pin: Option<Pin>,
    scroll: Option<(ScrollHandle, usize)>,
    /// Laid out side by side with the menu's other rows: Left and Right move between them.
    horizontal: bool,
    /// Where it was drawn, for a pane to scroll the row chosen into view.
    bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
}
#[derive(Default)]
struct Navigation {
    selected: Option<usize>,
    /// Only the first layout of a keyboard-opened menu follows its checked choice.
    opening: bool,
    /// Whether the pointer has moved over this menu: Enter then means no row by default.
    pointed: bool,
    rows: Vec<Row>,
    /// A pane of the main window walked as a menu while it holds the focus.
    pane: Option<Pane>,
}
struct Pane {
    /// What scrolls the pane.
    scroll: ScrollHandle,
    /// The focus the pane's keys come through.
    owner: FocusHandle,
    /// Whether the chosen row is shown: the keyboard was used last.
    outlined: bool,
}
/// A menu window's or a pane's rows are its window's; those of a menu drawn inside its
/// window are that menu element's.
type NavKey = (WindowId, Option<GlobalElementId>);
#[derive(Default)]
struct Navigations(HashMap<NavKey, Navigation>);
impl Global for Navigations {}

fn window_key(window: &Window) -> NavKey {
    (window.window_handle().window_id(), None)
}

impl Navigation {
    fn begin_menu(&mut self, keyboard: bool) {
        self.opening = keyboard && self.rows.is_empty() && self.selected.is_none() && !self.pointed;
        self.rows.clear();
    }

    fn register_row(&mut self, index: usize, initial: Option<usize>) -> bool {
        if self.opening && index == 0 {
            self.selected = Some(initial.unwrap_or(0));
        }
        self.selected == Some(index)
    }
}

/// Starts a menu's rows for this frame, before its choices are known.
pub(super) fn begin(window: &Window, keyboard: bool, cx: &mut App) {
    cx.default_global::<Navigations>()
        .0
        .entry(window_key(window))
        .or_default()
        .begin_menu(keyboard);
}
/// Starts the rows of a pane that the keyboard walks as a menu's while `owner` holds the
/// focus; `scroll` brings the row chosen into view. The row chosen shows while the
/// keyboard is used, the first at first, and stays chosen while the pointer is: a row
/// clicked keeps the focus, so Space runs it again.
pub(crate) fn begin_pane(window: &Window, owner: &FocusHandle, scroll: ScrollHandle, cx: &mut App) {
    let focused = owner.is_focused(window);
    let outlined = focused && window.last_input_was_keyboard();
    let nav = cx
        .default_global::<Navigations>()
        .0
        .entry(window_key(window))
        .or_default();
    nav.rows.clear();
    nav.pane = Some(Pane {
        scroll,
        owner: owner.clone(),
        outlined,
    });
    nav.selected = pane_selection(nav.selected, focused, outlined);
}

/// A pane's chosen row: none once it lost the focus, the first when the keyboard comes
/// without one, else the one kept, which a click on a row may have chosen.
fn pane_selection(selected: Option<usize>, focused: bool, outlined: bool) -> Option<usize> {
    match selected {
        _ if !focused => None,
        None if outlined => Some(0),
        kept => kept,
    }
}

/// A key on a pane begun with `begin_pane`; true when it took it.
pub(crate) fn pane_key(key_name: &str, window: &mut Window, cx: &mut App) -> bool {
    let id = window_key(window);
    if !cx
        .default_global::<Navigations>()
        .0
        .get(&id)
        .is_some_and(|nav| {
            nav.pane
                .as_ref()
                .is_some_and(|pane| pane.owner.is_focused(window))
        })
    {
        return false;
    }
    let taken = key(key_name, window, cx);
    if let Some(nav) = cx.default_global::<Navigations>().0.get(&id) {
        if let (Some(Pane { scroll, .. }), Some(index)) = (&nav.pane, nav.selected) {
            // The first and last rows show the pane's ends, whatever stands outside its
            // scrolling, as the pages above the settings.
            let mut offset = scroll.offset();
            if index == 0 {
                offset.y = px(0.0);
                scroll.set_offset(offset);
            } else if index + 1 == nav.rows.len() {
                offset.y = -scroll.max_offset().y;
                scroll.set_offset(offset);
            } else if let Some(row) = nav.rows.get(index) {
                reveal(scroll, row.bounds.get(), window.rem_size());
            }
        }
    }
    taken
}

/// Scrolls `scroll` so that `row`, as last drawn, shows whole, going on to a near end as
/// GPUI does for the focus (`gpui::reveal_offset`). A row already whole keeps what the wheel
/// left.
pub(crate) fn reveal(scroll: &ScrollHandle, row: Bounds<Pixels>, rem: Pixels) {
    let viewport = scroll.bounds();
    if row.size.height <= px(0.0) || viewport.size.height <= px(0.0) {
        return;
    }
    let mut offset = scroll.offset();
    let max = scroll.max_offset().y;
    if let Some(y) = reveal_offset(viewport, offset.y, max, row.top(), row.bottom(), rem) {
        offset.y = y;
        scroll.set_offset(offset);
    }
}

/// Brings the row it is drawn in into view in `scroll`, once drawn: the child of a list's
/// cursor row after the keyboard moved it.
pub(crate) fn reveal_when_drawn(scroll: ScrollHandle) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            reveal(&scroll, bounds, window.rem_size());
            // A refresh is dropped while drawing: the next frame shows it.
            window.on_next_frame(|window, _| window.refresh());
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

pub(super) fn remove(id: WindowId, cx: &mut App) {
    cx.default_global::<Navigations>()
        .0
        .retain(|key, _| key.0 != id);
}

pub(super) fn pointer(window: &mut Window, cx: &mut App) {
    pointer_at(&window_key(window), window, cx);
}

fn pointer_at(key: &NavKey, window: &mut Window, cx: &mut App) {
    if cx
        .default_global::<Navigations>()
        .0
        .get_mut(key)
        .is_some_and(|nav| {
            nav.pointed = true;
            nav.selected.take().is_some()
        })
    {
        window.refresh();
    }
}

pub(super) fn key(key: &str, window: &mut Window, cx: &mut App) -> bool {
    key_at(&window_key(window), key, window, cx)
}

fn key_at(nav_key: &NavKey, key: &str, window: &mut Window, cx: &mut App) -> bool {
    let nav = cx
        .default_global::<Navigations>()
        .0
        .entry(nav_key.clone())
        .or_default();
    if nav.rows.is_empty() {
        return false;
    }
    let count = nav.rows.len();
    match key {
        "up" | "down" | "home" | "end" => {
            nav.selected = selection(nav.selected, count, key);
            if let Some((scroll, index)) = &nav.rows[nav.selected.unwrap()].scroll {
                scroll.scroll_to_item(*index);
            }
            window.refresh();
        }
        "left" | "right" if nav.rows.iter().all(|row| row.horizontal) => {
            nav.selected = selection(
                nav.selected,
                count,
                if key == "left" { "up" } else { "down" },
            );
            window.refresh();
        }
        "left" | "right" => {
            // Left is the menu's own key elsewhere: the caller closes a submenu with it.
            let adjust = nav
                .selected
                .and_then(|index| nav.rows.get(index))
                .and_then(|row| row.adjust.clone());
            if let Some(adjust) = adjust {
                adjust(key == "right", window, cx);
            } else if key == "left" {
                return false;
            } else {
                let Some(index) = keyboard_row(nav, count) else {
                    return false;
                };
                let Some(submenu) = nav.rows[index].submenu.clone() else {
                    return false;
                };
                submenu(window, cx);
            }
        }
        "enter" | "space" => {
            if let Some(index) = keyboard_row(nav, count) {
                let action = nav.rows[index].action.clone();
                action(window, cx);
            }
        }
        "p" => {
            let pointer = window.mouse_position();
            let under_pointer = |row: &&Row| {
                let place = row.pin.as_ref().and_then(|(_, bounds)| bounds.get());
                nav.pointed && place.is_some_and(|place| place.contains(&pointer))
            };
            let row = match nav.selected {
                Some(index) => nav.rows.get(index),
                None => nav.rows.iter().find(under_pointer),
            };
            let Some((toggle, _)) = row.and_then(|row| row.pin.clone()) else {
                return false;
            };
            super::with_owner(window, cx, |_, cx| toggle(cx));
            window.refresh();
        }
        _ => return false,
    }
    true
}

/// The row the keyboard chose in the menu drawn in `window`, among those that can be.
pub(crate) fn chosen_row(window: &Window, cx: &App) -> Option<usize> {
    let nav = cx.try_global::<Navigations>()?.0.get(&window_key(window))?;
    nav.selected.or(nav.opening.then_some(0))
}

/// The row Enter or Right acts on: the one chosen with the arrows, else the first while
/// only the keyboard has been used. Once the pointer has moved over the menu, a row it
/// rests on must not make Enter run the first one.
fn keyboard_row(nav: &Navigation, count: usize) -> Option<usize> {
    match nav.selected.filter(|index| *index < count) {
        Some(index) => Some(index),
        None if !nav.pointed && count > 0 => Some(0),
        None => None,
    }
}

fn selection(current: Option<usize>, count: usize, key: &str) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match key {
        "home" => 0,
        "end" => count - 1,
        "up" => current
            .filter(|index| *index < count)
            .map_or(count - 1, |index| (index + count - 1) % count),
        _ => current
            .filter(|index| *index < count)
            .map_or(0, |index| (index + 1) % count),
    })
}

#[derive(IntoElement)]
pub(crate) struct KeyboardItem {
    row: Stateful<Div>,
    action: Action,
    submenu: Option<Action>,
    scroll: Option<(ScrollHandle, usize)>,
    adjust: Option<Adjust>,
    pin: Option<Pin>,
    horizontal: bool,
    focus_on_click: bool,
    initial: Option<usize>,
}
pub(crate) fn item(
    row: Stateful<Div>,
    action: Action,
    submenu: Option<Action>,
    scroll: Option<(ScrollHandle, usize)>,
) -> KeyboardItem {
    KeyboardItem {
        row,
        action,
        submenu,
        scroll,
        adjust: None,
        pin: None,
        horizontal: false,
        focus_on_click: false,
        initial: None,
    }
}
impl KeyboardItem {
    /// Index among enabled rows, known before the first row is drawn.
    pub(crate) fn start_at(mut self, initial: Option<usize>) -> Self {
        self.initial = initial;
        self
    }

    /// Left and Right change the row's value instead of leaving or opening a submenu.
    pub(crate) fn adjust(mut self, adjust: Adjust) -> Self {
        self.adjust = Some(adjust);
        self
    }
    pub(crate) fn pin(mut self, pin: Option<Pin>) -> Self {
        self.pin = pin;
        self
    }
    /// One of a line of buttons, which Left and Right walk through as Up and Down do.
    pub(crate) fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }
    /// In a pane, a left click gives the pane the focus and chooses the row, as GTK and
    /// Windows focus a drop-down list clicked: Escape on the list it opens comes back to
    /// it and Space opens it again.
    pub(crate) fn focus_on_click(mut self) -> Self {
        self.focus_on_click = true;
        self
    }
}
impl RenderOnce for KeyboardItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let drawn = integrated::current();
        let menu = drawn.is_some() || super::is_menu(window, cx);
        let nav = cx
            .default_global::<Navigations>()
            .0
            .entry(drawn.unwrap_or_else(|| window_key(window)))
            .or_default();
        let pane = !menu && nav.pane.is_some();
        if !menu && !pane {
            return self.row;
        }
        let owner = nav
            .pane
            .as_ref()
            .filter(|_| pane)
            .map(|pane| (pane.owner.clone(), pane.outlined));
        let index = nav.rows.len();
        let bounds = Rc::new(std::cell::Cell::new(Bounds::default()));
        nav.rows.push(Row {
            action: self.action,
            submenu: self.submenu,
            scroll: self.scroll,
            adjust: self.adjust,
            pin: self.pin,
            horizontal: self.horizontal,
            bounds: bounds.clone(),
        });
        let selected = nav.register_row(index, self.initial);
        if nav.opening && selected {
            if let Some((scroll, item)) = &nav.rows[index].scroll {
                scroll.scroll_to_item(*item);
            }
        }
        let theme = *crate::theme::OxydeTheme::global(cx);
        let Some((owner, outlined)) = owner else {
            return self.row.when(selected, |row| row.bg(theme.menu_hover));
        };
        let key = window_key(window);
        // Registered after the row's own listeners, this one runs before them, which may
        // stop the event.
        let row = self.row.when(self.focus_on_click, |row| {
            row.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if let Some(nav) = cx.default_global::<Navigations>().0.get_mut(&key) {
                    nav.selected = Some(index);
                }
                window.focus(&owner, cx);
            })
        });
        // In a pane, the keyboard's row is outlined, as the lists' cursor.
        row.relative()
            .child(
                canvas(move |row, _, _| bounds.set(row), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .when(selected && outlined, |row| {
                row.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(rems(0.3125))
                        .border(rems(0.0625))
                        .border_color(theme.accent),
                )
            })
    }
}

mod integrated;
pub(crate) use integrated::{integrated, shown_apart_from_pointer};

#[cfg(test)]
#[path = "tests/keyboard.rs"]
mod tests;
