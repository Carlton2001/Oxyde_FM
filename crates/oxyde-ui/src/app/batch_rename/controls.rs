//! The window's controls, on the shared elements: what they look like and how the
//! keyboard reaches them. What they do stays with their caller.
use super::BatchRenameWindow;
use crate::components::select_menu;
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::{bar_button, button, checkbox::checkbox, focus_ring};
use crate::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;

impl BatchRenameWindow {
    /// Remembers where the button `id` is, for the list it opens.
    fn measured(&self, id: &SharedString) -> impl IntoElement {
        let (anchors, id) = (self.anchors.clone(), id.clone());
        canvas(
            move |bounds, _, _| {
                anchors.borrow_mut().insert(id, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    /// Opens the list `id` on a press, or on Enter, Space and Down. The press goes on, for
    /// the button to take the focus: Escape on its list comes back to it.
    fn opens(
        &self,
        control: Stateful<Div>,
        id: &SharedString,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (press, click, key) = (id.clone(), id.clone(), id.clone());
        control
            .tab_index(0)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| this.toggle_menu(press.clone(), cx)),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.is_keyboard() {
                    this.toggle_menu(click.clone(), cx);
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "down" && !event.keystroke.modifiers.modified() {
                    this.toggle_menu(key.clone(), cx);
                    cx.stop_propagation();
                }
            }))
    }

    /// Makes a button open the list `id` under itself.
    pub(super) fn lists(
        &self,
        control: Stateful<Div>,
        id: &SharedString,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let control = control.relative().child(self.measured(id));
        self.opens(control, id, cx)
    }

    /// A field-like button showing a choice and opening its list.
    pub(super) fn select(
        &self,
        id: impl Into<SharedString>,
        value: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = id.into();
        let theme = *cx.theme();
        let open = self.menu.as_ref().is_some_and(|menu| menu.id == id);
        let trigger = select_menu::trigger(id.clone(), value.into(), open, true, cx)
            .w_full()
            .focus_visible(move |style| style.border_color(theme.accent))
            .child(self.measured(&id));
        self.opens(trigger, &id, cx)
    }

    /// A text button opening a menu, with its chevron.
    pub(super) fn menu_button(
        &self,
        id: impl Into<SharedString>,
        icon: &'static str,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = id.into();
        let theme = *cx.theme();
        let style = button::button_style(
            div().id(id.clone()),
            theme,
            button::ButtonVariant::Secondary,
            true,
        );
        let control = button::action(style)
            .relative()
            .min_w_0()
            .focus_visible(move |style| style.border_color(theme.accent))
            .child(self.measured(&id))
            .child(glyph(icon, theme.text))
            .child(div().min_w_0().truncate().child(label.into()))
            .child(button::menu_chevron(false, theme.text));
        self.opens(control, &id, cx)
    }

    /// A cell of the bar opening a menu, as those of a pane's bars. Lit while its menu is
    /// open, or while `active`.
    pub(super) fn bar_menu(
        &self,
        id: impl Into<SharedString>,
        icon: &'static str,
        label: impl Into<SharedString>,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = id.into();
        let theme = *cx.theme();
        let open = self.menu.as_ref().is_some_and(|menu| menu.id == id);
        let active = active || open;
        let color = bar_button::icon_color(true, active, theme);
        let cell = bar_button::cell(id.clone(), crate::style::NAV_BAR_HEIGHT);
        let cell = bar_button::fill(cell, true, active, theme);
        let control = bar_button::labelled(cell, rems(0.375))
            .relative()
            .min_w_0()
            // Only the keyboard's focus colors it.
            .border(rems(0.0625))
            .border_color(transparent_black())
            .focus_visible(move |style| style.border_color(theme.accent))
            .text_color(color)
            .child(self.measured(&id))
            .child(bar_button::icon(icon, color))
            .child(div().min_w_0().truncate().child(label.into()))
            .child(button::menu_chevron(open, color));
        self.opens(control, &id, cx)
    }

    /// A box and its label, on one line.
    pub(super) fn check(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        checked: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        check_box(id, checked, false, cx, toggle)
            .gap(rems(0.5))
            .child(div().min_w_0().child(label.into()))
    }
}

/// A box alone: the caller may add what it checks beside it.
pub(super) fn check_box(
    id: impl Into<ElementId>,
    checked: bool,
    partial: bool,
    cx: &mut Context<BatchRenameWindow>,
    toggle: impl Fn(&mut BatchRenameWindow, &mut Window, &mut Context<BatchRenameWindow>) + 'static,
) -> Stateful<Div> {
    let theme = *cx.theme();
    div()
        .id(id)
        .flex()
        .items_center()
        .rounded(rems(0.25))
        .tab_index(0)
        .focus_visible(move |style| {
            style.shadow(focus_ring::shadows(&theme, theme.active_background))
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            toggle(this, window, cx);
        }))
        .child(checkbox(theme, checked, partial))
}

/// An icon at the size of a text button's.
pub(super) fn glyph(path: &'static str, color: Hsla) -> Svg {
    svg()
        .path(path)
        .size(rems(0.875))
        .flex_none()
        .text_color(color)
}

/// A small square button naming its action in a tooltip.
pub(super) fn icon_button(
    id: impl Into<ElementId>,
    icon: &'static str,
    tooltip: SharedString,
    enabled: bool,
    cx: &mut Context<BatchRenameWindow>,
    press: impl Fn(&mut BatchRenameWindow, &mut Window, &mut Context<BatchRenameWindow>) + 'static,
) -> Stateful<Div> {
    let theme = *cx.theme();
    div()
        .id(id)
        .relative()
        .flex_none()
        .size(rems(1.75))
        .rounded(rems(0.25))
        .flex()
        .items_center()
        .justify_center()
        .fixed_tooltip(Tooltip::text(tooltip))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(enabled, |button| {
            button
                .tab_index(0)
                .focus_visible(move |style| {
                    style.shadow(focus_ring::shadows(&theme, theme.active_background))
                })
                .hover(move |style| style.bg(theme.control_hover))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    press(this, window, cx);
                }))
        })
        .child(glyph(
            icon,
            if enabled {
                theme.text
            } else {
                theme.icon_disabled
            },
        ))
}

/// A text that acts, for the secondary actions of a rule.
pub(super) fn link(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: SharedString,
    cx: &mut Context<BatchRenameWindow>,
    press: impl Fn(&mut BatchRenameWindow, &mut Window, &mut Context<BatchRenameWindow>) + 'static,
) -> Stateful<Div> {
    let theme = *cx.theme();
    div()
        .id(id)
        .flex_none()
        .h(rems(1.75))
        .px(rems(0.375))
        .rounded(rems(0.25))
        .flex()
        .items_center()
        .gap(rems(0.375))
        .text_color(theme.accent)
        .tab_index(0)
        .focus_visible(move |style| {
            style.shadow(focus_ring::shadows(&theme, theme.active_background))
        })
        .hover(move |style| style.bg(theme.control_hover))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            press(this, window, cx);
        }))
        .child(glyph(icon, theme.accent))
        .child(label)
}

/// A control under its name.
pub(super) fn labelled(label: SharedString, control: impl IntoElement, theme: OxydeTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(rems(0.25))
        .child(
            div()
                .text_size(rems(0.75))
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(control)
}
