use super::{PropertiesDialog, PropertiesTab, PropertiesWindow};
use crate::ui::elements::segmented::{segment, segmented, SegmentPlace};
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::OxydeTheme;
use gpui::prelude::FluentBuilder;
use gpui::*;

/// General first, then the tab the item has: Shortcut on Windows, Permissions
/// elsewhere, as one segmented control centered under the title.
pub(super) fn render(
    dialog: &PropertiesDialog,
    handle: &Entity<PropertiesWindow>,
    has_shortcut: bool,
    has_permissions: bool,
    theme: OxydeTheme,
    cx: &mut Context<PropertiesWindow>,
) -> Option<Div> {
    if !has_shortcut && !has_permissions {
        return None;
    }
    let mut control = segmented("properties-tabs", None, theme)
        .track_focus(&dialog.tabs_focus)
        .focus_visible(move |style| style.border_color(theme.accent));
    let count = 1 + usize::from(has_shortcut) + usize::from(has_permissions);
    let mut index = 0;
    for (tab, id, message, icon, shown) in [
        (
            PropertiesTab::General,
            "properties-general-tab",
            Message::PropertiesGeneral,
            "icons/file-text.svg",
            true,
        ),
        (
            PropertiesTab::Shortcut,
            "properties-shortcut-tab",
            Message::PropertiesShortcut,
            "icons/link.svg",
            has_shortcut,
        ),
        (
            PropertiesTab::Permissions,
            "properties-permissions-tab",
            Message::PropertiesPermissions,
            "icons/key.svg",
            has_permissions,
        ),
    ] {
        if !shown {
            continue;
        }
        let select = handle.clone();
        let active = tab == dialog.tab;
        control = control.child(
            segment(id, active, true, theme)
                .place(index, count)
                .px(rems(0.875))
                .child(
                    svg()
                        .path(icon)
                        .size(rems(0.875))
                        .flex_none()
                        .text_color(if active { theme.accent } else { theme.text }),
                )
                .child(cx.i18n().text(message))
                .when(!active, |segment| {
                    segment.on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        select.update(cx, |this, cx| this.select_properties_tab(tab, window, cx));
                    })
                }),
        );
        index += 1;
    }
    Some(
        div()
            .flex()
            .flex_none()
            .justify_center()
            .px(rems(1.0))
            .pt(rems(0.75))
            .child(control),
    )
}

impl PropertiesWindow {
    /// The tabs the item has, in their order.
    fn properties_tabs(dialog: &PropertiesDialog) -> Vec<PropertiesTab> {
        let mut tabs = vec![PropertiesTab::General];
        if dialog
            .properties
            .as_ref()
            .is_some_and(|properties| properties.shortcut.is_some())
        {
            tabs.push(PropertiesTab::Shortcut);
        }
        if dialog.permissions.is_some() {
            tabs.push(PropertiesTab::Permissions);
        }
        tabs
    }

    /// Ctrl+Tab, Ctrl+Page Down, or an arrow on the tabs: the next tab, or the previous.
    pub(super) fn step_properties_tab(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = &self.properties_dialog else {
            return;
        };
        let tabs = Self::properties_tabs(dialog);
        let Some(index) = tabs.iter().position(|tab| *tab == dialog.tab) else {
            return;
        };
        if tabs.len() < 2 {
            return;
        }
        let next = (index + if forward { 1 } else { tabs.len() - 1 }) % tabs.len();
        // The control holding the keyboard may leave with its tab.
        let refocus = (!dialog.tabs_focus.is_focused(window)).then(|| dialog.focus.clone());
        self.select_properties_tab(tabs[next], window, cx);
        if let Some(focus) = refocus {
            window.focus(&focus, cx);
        }
    }
}
