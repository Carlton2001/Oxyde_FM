//! The menu a drop made with the secondary button opens where the items land, as in
//! Explorer: Copy, Move, Create shortcut or Extract here, or nothing.
use super::super::new_link::per_system;
use super::super::{ContextMenuContent, ContextMenuInstance, OxydeApp};
use crate::components::dropdown::{DropdownItem, IconName};
use crate::i18n::{I18nContext, Message};
use gpui::*;
use std::{cell::RefCell, rc::Rc};

/// What a drop menu acts on. Only its entries hold it: a menu closed without a choice
/// drops it, and with it the streams another application offered.
pub(crate) struct PendingDrop {
    paths: Vec<String>,
    target: String,
    can_move: bool,
    can_link: bool,
    streamed: Option<crate::platform::StreamedFiles>,
}

impl PendingDrop {
    pub(crate) fn new(paths: Vec<String>, target: String, can_move: bool) -> Self {
        let linkable = crate::app::new_link::linkable;
        let can_link = linkable(&target) && paths.iter().all(|path| linkable(path));
        Self {
            can_link,
            paths,
            target,
            can_move,
            streamed: None,
        }
    }

    /// Files another application offers as streams: only a copy can take them.
    pub(crate) fn streamed(streamed: crate::platform::StreamedFiles, target: String) -> Self {
        Self {
            paths: Vec::new(),
            target,
            can_move: false,
            can_link: false,
            streamed: Some(streamed),
        }
    }
}

#[derive(Clone, Copy)]
enum Choice {
    Copy,
    Move,
    Link,
    Extract,
}

/// Extraction writes into a real folder, never inside an archive or a virtual place.
fn extracts_into(target: &str) -> bool {
    std::path::Path::new(target).is_absolute()
        && !target.contains("://")
        && oxyde_core::utils::archive::split_virtual_path(target).is_none()
}

impl OxydeApp {
    pub(crate) fn open_drop_menu(&mut self, drop: PendingDrop, cx: &mut Context<Self>) {
        let handle = cx.entity();
        // Every dropped item must be an archive Extract Here takes, as in the item menu.
        let extract = drop.streamed.is_none()
            && extracts_into(&drop.target)
            && self
                .files_for_action(&drop.paths, false)
                .iter()
                .all(|file| file.is_navigable_archive());
        let can_move = drop.can_move && drop.streamed.is_none();
        let can_link = drop.can_link;
        let pending = Rc::new(RefCell::new(Some(drop)));
        let entry = |message: Message, icon: Option<IconName>, choice: Option<Choice>| {
            let handle = handle.clone();
            let pending = pending.clone();
            let mut item = DropdownItem::new(cx.i18n().text(message).to_string(), move |_, cx| {
                let drop = pending.borrow_mut().take();
                handle.update(cx, |this, cx| {
                    this.context_menus.clear();
                    if let (Some(drop), Some(choice)) = (drop, choice) {
                        this.run_drop_choice(drop, choice, cx);
                    }
                    cx.notify();
                });
            });
            item.icon = icon;
            item
        };
        let mut items = vec![entry(
            Message::DropCopyHere,
            Some(IconName::Copy),
            Some(Choice::Copy),
        )];
        if can_move {
            items.push(entry(
                Message::DropMoveHere,
                Some(IconName::Scissors),
                Some(Choice::Move),
            ));
        }
        if can_link {
            let message = per_system(Message::DropCreateLinkHere, Message::DropCreateShortcutHere);
            items.push(entry(message, Some(IconName::Link), Some(Choice::Link)));
        }
        if extract {
            items.push(entry(
                Message::DropExtractHere,
                Some(IconName::ArchiveRestore),
                Some(Choice::Extract),
            ));
        }
        items.push(DropdownItem::separator());
        items.push(entry(Message::Cancel, Some(IconName::X), None));
        self.context_menus.clear();
        self.context_menus.push(ContextMenuInstance {
            shortcuts: false,
            native_bounds: None,
            position: self.last_release,
            content: ContextMenuContent::Items(items),
            scroll_handle: UniformListScrollHandle::new(),
            width: px(0.0),
            open_left: false,
            hovered_item: None,
            native_request_id: None,
            open_up: false,
        });
        cx.notify();
    }

    fn run_drop_choice(&mut self, drop: PendingDrop, choice: Choice, cx: &mut Context<Self>) {
        let PendingDrop {
            paths,
            target,
            streamed,
            ..
        } = drop;
        match (choice, streamed) {
            (Choice::Copy, Some(streamed)) => self.import_streamed_files(streamed, target, cx),
            (_, Some(_)) => {}
            (Choice::Copy, None) => self.execute_file_copy(paths, target, cx),
            (Choice::Move, None) => self.execute_file_move(paths, target, cx),
            (Choice::Link, None) => self.create_links_into(paths, target, cx),
            (Choice::Extract, None) => self.extract_archives_into(&paths, &target, cx),
        }
    }
}
