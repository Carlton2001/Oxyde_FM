//! The context menu of the content: Copy, then Select all, for selectable text (text
//! files, rendered Markdown and PDFs whose text the platform lays out), and Copy image
//! for a picture. A right press keeps the current selection.
use super::{content::Content, Viewer};
use crate::{
    components::{
        dropdown::{DropdownItem, GenericDropdown, IconName},
        popup,
    },
    i18n::{I18nContext, Message},
};
use gpui::*;
use std::rc::Rc;

pub(super) struct TextMenu {
    position: Point<Pixels>,
    scroll: UniformListScrollHandle,
}

impl Viewer {
    fn has_selectable_text(&self) -> bool {
        match &self.content {
            Content::Text(_) | Content::Markdown(_) => true,
            Content::Pdf(pdf) => pdf.selectable,
            _ => false,
        }
    }

    fn text_selected(&self) -> bool {
        match &self.content {
            Content::Text(text) => text.selected_text().is_some(),
            Content::Markdown(document) => document.selected_text().is_some(),
            Content::Pdf(pdf) => pdf.has_selection(),
            _ => false,
        }
    }

    fn has_content_menu(&self) -> bool {
        self.has_selectable_text() || self.shows_image()
    }

    /// A right press on the content; `false` when it holds nothing to copy.
    pub(super) fn open_text_menu(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.has_content_menu() {
            return false;
        }
        self.text_menu = Some(TextMenu {
            position: popup::owner_point(window, cx, position),
            scroll: UniformListScrollHandle::new(),
        });
        cx.notify();
        true
    }

    fn text_menu_items(&self, cx: &mut Context<Self>) -> Vec<DropdownItem> {
        let viewer = cx.entity().downgrade();
        if self.shows_image() {
            let copy = DropdownItem::new(
                cx.i18n().text(Message::CopyImage).to_string(),
                move |_, cx| {
                    let _ = viewer.update(cx, |this, cx| this.copy_image(cx));
                },
            );
            return vec![copy.icon(IconName::Copy)];
        }
        let entry = |label: Message, icon: IconName, key: &'static str, cx: &App| {
            let viewer = viewer.clone();
            let mut item = DropdownItem::new(cx.i18n().text(label).to_string(), move |_, cx| {
                let _ = viewer.update(cx, |this, cx| {
                    this.text_shortcut(key, cx)
                        || this.markdown_shortcut(key, cx)
                        || this.pdf_shortcut(key, cx)
                });
            });
            item.icon = Some(icon);
            item
        };
        let mut copy = entry(Message::Copy, IconName::Copy, "c", cx);
        copy.is_dimmed = !self.text_selected();
        vec![
            copy,
            DropdownItem::separator(),
            entry(Message::SelectAll, IconName::SquaresUnite, "a", cx),
        ]
    }

    /// Shows the open menu: a popup window where the platform allows it, else
    /// drawn over `root`.
    pub(super) fn render_text_menu(
        &mut self,
        root: Stateful<Div>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if self.text_menu.is_some() && !self.has_content_menu() {
            self.text_menu = None;
        }
        let Some(menu) = &self.text_menu else {
            return root;
        };
        let (position, scroll) = (menu.position, menu.scroll.clone());
        let items = self.text_menu_items(cx);
        let handle = cx.entity();
        if popup::supported(window, cx) {
            popup::text_menu(
                "viewer-text-menu",
                popup::PopupAnchor::point(position, false),
                handle.clone(),
                handle,
                items,
                scroll.clone(),
                None,
                window,
                cx,
                move |view| {
                    view.text_menu
                        .as_ref()
                        .is_some_and(|menu| Rc::ptr_eq(&menu.scroll.0, &scroll.0))
                },
                |view, _, cx| {
                    view.text_menu = None;
                    cx.notify();
                },
            );
            return root;
        }
        let close = handle.clone();
        root.child(deferred(
            anchored()
                .position(position)
                .snap_to_window()
                .child(GenericDropdown {
                    id: "viewer-text-menu".into(),
                    items,
                    pins: Default::default(),
                    reserve_icon_space: true,
                    is_context_menu: true,
                    shortcuts: true,
                    scroll_handle: scroll,
                    h_app: handle,
                    on_drag: Rc::new(|_, _, _, _, _| {}),
                    on_close: Rc::new(move |_, cx| {
                        close.update(cx, |view, cx| {
                            view.text_menu = None;
                            cx.notify();
                        })
                    }),
                    on_outside: None,
                    is_dragging: false,
                    width: None,
                    min_width: None,
                    max_height: crate::components::client_decorations::content_bounds(window)
                        .size
                        .height
                        .as_f32(),
                    header: None,
                    footer: None,
                    on_item_hover: None,
                    on_width_calculated: None,
                    on_hover_change: None,
                }),
        ))
    }
}
