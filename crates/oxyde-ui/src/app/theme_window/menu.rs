//! The commands on one theme of the gallery, from a right click or the Menu key.

use super::draft::theme_name;
use super::ThemeWindow;
use crate::components::client_decorations;
use crate::components::dropdown::{DropdownItem, GenericDropdown, IconName};
use crate::components::popup;
use crate::i18n::{I18nContext, Message};
use crate::theme::{is_light_choice, ThemeChoice};
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

const ID: &str = "theme-menu";

pub(super) struct ThemeMenu {
    pub(super) choice: ThemeChoice,
    position: Point<Pixels>,
    scroll: UniformListScrollHandle,
}

impl ThemeWindow {
    /// The theme stays as it is: only its menu opens, without a preview.
    pub(super) fn open_menu(
        &mut self,
        choice: ThemeChoice,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(ThemeMenu {
            choice,
            position,
            scroll: UniformListScrollHandle::new(),
        });
        cx.notify();
    }

    /// The Menu key opens the menu of the card the keyboard is on, over its miniature.
    pub(super) fn open_keyboard_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((light, choice)) = self.cursor_theme(window, cx) else {
            return false;
        };
        let Some(card) = self.cursor_bounds[usize::from(light)].get() else {
            return false;
        };
        // A card scrolled away comes back; its menu stays within the window.
        self.reveal = Some(light);
        let shown = client_decorations::content_bounds(window);
        let position = card.center().max(&shown.origin).min(&shown.bottom_right());
        self.open_menu(choice, position, cx);
        true
    }

    /// An entry whose action runs in this window, not in the menu's own.
    fn entry(
        &self,
        message: Message,
        icon: Option<IconName>,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> DropdownItem {
        let this = cx.entity().downgrade();
        let action = Rc::new(action);
        let mut item = DropdownItem::new(cx.i18n().text(message).to_string(), move |window, cx| {
            let (this, action) = (this.clone(), action.clone());
            let owner = popup::owner(window, cx).unwrap_or_else(|| window.window_handle());
            cx.defer(move |cx| {
                let _ = owner.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| action(this, window, cx));
                });
            });
        });
        item.icon = icon;
        item
    }

    fn menu_items(&self, choice: &ThemeChoice, cx: &Context<Self>) -> Vec<DropdownItem> {
        let Some(owner) = self.owner.upgrade() else {
            return Vec::new();
        };
        let app = owner.read(cx);
        let (selection, custom) = (&app.theme_selection, app.custom_themes());
        let of_choice = |action: fn(&mut Self, ThemeChoice, &mut Window, &mut Context<Self>)| {
            let choice = choice.clone();
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                action(this, choice.clone(), window, cx)
            }
        };
        let choose = match (selection.follows_system(), is_light_choice(choice, custom)) {
            (false, _) => Message::ThemeUse,
            (true, true) => Message::ThemeUseLight,
            (true, false) => Message::ThemeUseDark,
        };
        let mut choose = self.entry(
            choose,
            None,
            cx,
            of_choice(|this, choice, _, cx| this.choose(choice, cx)),
        );
        // The other mode's theme, once chosen, can still be seen again.
        if selection.selects(choice) {
            choose.icon = Some(IconName::CheckedChoice);
            choose.is_dimmed = selection.in_view() == choice;
        }
        let create = self.entry(
            Message::ThemeCreateFrom,
            Some(IconName::Plus),
            cx,
            of_choice(|this, choice, window, cx| this.start_draft(choice, true, window, cx)),
        );
        let ThemeChoice::Custom(id) = choice else {
            return vec![choose, DropdownItem::separator(), create];
        };
        let edit = self.entry(
            Message::ThemeEditCommand,
            Some(IconName::Pencil),
            cx,
            of_choice(|this, choice, window, cx| this.start_draft(choice, false, window, cx)),
        );
        let (id, name) = (id.clone(), theme_name(choice, custom, cx));
        let delete = self.entry(
            Message::ThemeDelete,
            Some(IconName::Trash),
            cx,
            move |this, window, cx| this.ask_delete(id.clone(), name.to_string(), window, cx),
        );
        vec![
            choose,
            DropdownItem::separator(),
            edit,
            create,
            DropdownItem::separator(),
            delete,
        ]
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// The open menu: a window of its own, or an element of this one where none can be.
    pub(super) fn render_menu(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let items = self.menu_items(&menu.choice, cx);
        let (position, scroll) = (menu.position, menu.scroll.clone());
        // These few entries never scroll: the state of a scrollbar is the application's.
        let (this, scrolled) = (cx.entity(), self.owner.upgrade()?);
        if popup::supported(window, cx) {
            popup::text_menu(
                ID,
                popup::PopupAnchor::point(position, false),
                this,
                scrolled,
                items,
                scroll.clone(),
                None,
                window,
                cx,
                move |view: &Self| {
                    let menu = view.menu.as_ref();
                    menu.is_some_and(|menu| Rc::ptr_eq(&menu.scroll.0, &scroll.0))
                },
                |view, _, cx| view.close_menu(cx),
            );
            return None;
        }
        let shown = client_decorations::content_bounds(window);
        let menu = GenericDropdown {
            id: ID.into(),
            items,
            pins: Default::default(),
            reserve_icon_space: true,
            is_context_menu: true,
            shortcuts: false,
            scroll_handle: scroll,
            h_app: scrolled,
            on_drag: Rc::new(|_, _, _, _, _| {}),
            on_close: Rc::new(move |_, cx| this.update(cx, |this, cx| this.close_menu(cx))),
            on_outside: None,
            is_dragging: false,
            width: None,
            min_width: None,
            max_height: shown.size.height.as_f32(),
            header: None,
            footer: None,
            on_item_hover: None,
            on_width_calculated: None,
            on_hover_change: None,
        };
        let place = anchored().position(position).snap_to_window().child(menu);
        Some(deferred(place).into_any_element())
    }
}
