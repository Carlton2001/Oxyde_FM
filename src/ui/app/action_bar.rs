//! The actions bar: the context menus of a pane laid out as a bar below its navigation
//! bar. It lists the selection's menu and the folder's together; an action they do not
//! offer stays in its place, greyed, and those that belong to one place only (the
//! trash, a network share, the grid) show only there.
use super::OxydeApp;
use crate::ui::components::dropdown::{DropdownItem, IconName};
use crate::ui::i18n::{I18n, I18nContext, Message};
use crate::ui::paths::paths_match;
use gpui::*;

/// Selections up to this size are listed again at each frame. A larger one is listed
/// again only when the selection, the folder or the history change: listing it copies it.
const LIVE_SELECTION: usize = 512;

/// What a fixed place stands for: a menu entry by its label, or the history entries,
/// whose labels name their operation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Entry {
    Label(Message),
    Undo,
    Redo,
}

/// How a button acts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Opens {
    /// Runs its entry.
    Action,
    /// Opens its menu under the button.
    Menu(Dropdown),
    /// Runs its entry; a chevron beside it opens its submenu, as Copy's.
    Split,
}

/// The menus a button opens, each by its own way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Dropdown {
    OpenWith,
    New,
    MoreOptions,
    /// The entry's own submenu, which opens alone at its root (Sort by, Filter by).
    Submenu,
}

/// A place the bar always shows, greyed where its action has no effect.
struct Slot {
    /// The entries it stands for, each with its icon; the first names it when none is
    /// offered.
    entries: &'static [(Entry, &'static str)],
    opens: Opens,
}

const fn slot(entries: &'static [(Entry, &'static str)]) -> Slot {
    Slot {
        entries,
        opens: Opens::Action,
    }
}

const fn menu(entries: &'static [(Entry, &'static str)], dropdown: Dropdown) -> Slot {
    Slot {
        entries,
        opens: Opens::Menu(dropdown),
    }
}

use Entry::Label;

/// The fixed places, in the menus' order.
const SLOTS: &[Slot] = &[
    slot(&[(Label(Message::Open), "icons/external-link.svg")]),
    menu(
        &[(Label(Message::OpenWith), "icons/app-window.svg")],
        Dropdown::OpenWith,
    ),
    slot(&[(Label(Message::OpenNewTab), "icons/square-plus.svg")]),
    slot(&[(Label(Message::OpenTerminal), "icons/terminal.svg")]),
    slot(&[
        (Label(Message::PinQuickAccess), "icons/pin.svg"),
        (Label(Message::UnpinQuickAccess), "icons/pin-off.svg"),
    ]),
    slot(&[
        (Label(Message::AddFavorite), "icons/star.svg"),
        (Label(Message::RemoveFavorite), "icons/star-off.svg"),
    ]),
    slot(&[(Label(Message::Cut), "icons/scissors.svg")]),
    Slot {
        entries: &[(Label(Message::Copy), "icons/copy.svg")],
        opens: Opens::Split,
    },
    slot(&[(Label(Message::Paste), "icons/clipboard-paste.svg")]),
    slot(&[(Label(Message::PasteIntoFolder), "icons/folder-down.svg")]),
    menu(
        &[(Label(Message::NewItem), "icons/plus.svg")],
        Dropdown::New,
    ),
    slot(&[(Label(Message::NewFolder), "icons/folder-plus.svg")]),
    slot(&[(
        Label(Message::SelectAll),
        "icons/square-dashed-mouse-pointer.svg",
    )]),
    slot(&[(Label(Message::InvertSelection), "icons/contrast.svg")]),
    slot(&[(Label(Message::Compress), "icons/archive.svg")]),
    slot(&[(Label(Message::OpExtractHere), "icons/archive-restore.svg")]),
    slot(&[(Label(Message::OpExtractTo), "icons/folder-input.svg")]),
    slot(&[(Entry::Undo, "icons/undo-2.svg")]),
    slot(&[(Entry::Redo, "icons/redo-2.svg")]),
    slot(&[(Label(Message::Rename), "icons/pencil.svg")]),
    slot(&[
        (Label(Message::Delete), "icons/trash.svg"),
        (Label(Message::TrashDeletePermanent), "icons/trash-2.svg"),
    ]),
    slot(&[(Label(Message::Properties), "icons/settings.svg")]),
    menu(
        &[(Label(Message::MoreOptions), "icons/ellipsis.svg")],
        Dropdown::MoreOptions,
    ),
];

/// Places shown on this system only: the menus never offer the others here.
fn slot_shown(slot: &Slot) -> bool {
    match slot.entries[0].0 {
        Label(Message::MoreOptions) => cfg!(target_os = "windows"),
        Label(Message::OpenTerminal) => oxyde_lib::platform::platform().offers_terminal(),
        _ => true,
    }
}

/// Entries acting on the whole place, which carry their label as the navigation bar's did.
const LABELLED: &[Message] = &[Message::TrashRestoreAll, Message::TrashDeleteAll];
/// Entries drawn in the error color.
const DESTRUCTIVE: &[Message] = &[Message::TrashDeletePermanent, Message::TrashDeleteAll];

/// Where a button's entry comes from, for the menus that read their target again.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Source {
    /// The selection's menu, built for this entry.
    Selection(String),
    /// The folder's menu.
    Folder,
}

#[derive(Clone)]
pub(crate) struct Button {
    pub(crate) icon: &'static str,
    pub(crate) label: SharedString,
    pub(crate) shortcut: Option<SharedString>,
    /// The entry it runs; none when its action has no effect here.
    pub(crate) item: Option<DropdownItem>,
    pub(crate) source: Source,
    pub(crate) opens: Opens,
    pub(crate) destructive: bool,
    pub(crate) labelled: bool,
    /// Delete, whose tooltip follows Shift.
    pub(crate) delete: bool,
}

#[derive(Clone)]
pub(crate) enum BarEntry {
    Button(Button),
    Separator,
}

/// What a large selection's bar was listed for.
#[derive(Clone, PartialEq, Eq)]
struct Listed {
    tab: String,
    path: String,
    selection: u64,
    target: Option<String>,
    files: usize,
    clipboard: bool,
    history: (bool, bool, bool, bool),
    trash_busy: bool,
    cards: bool,
    shift: bool,
}

/// A pane's bar, kept from frame to frame with its scroll.
#[derive(Default)]
pub(crate) struct ActionBar {
    pub(crate) entries: Vec<BarEntry>,
    pub(crate) scroll: ScrollHandle,
    listed: Option<Listed>,
}

/// Lays out the entries of the selection's menu and of the folder's as the bar's
/// buttons: the fixed places in their sections, the entries of one place only after
/// those of their section, and a separator between sections.
fn arrange(
    selection: &[(DropdownItem, Source)],
    folder: &[DropdownItem],
    i18n: &I18n,
    shown: impl Fn(&Slot) -> bool,
) -> Vec<BarEntry> {
    let offered: Vec<(&DropdownItem, Source)> = selection
        .iter()
        .map(|(item, source)| (item, source.clone()))
        .chain(folder.iter().map(|item| (item, Source::Folder)))
        .filter(|(item, _)| !matches!(item.icon, Some(IconName::Separator)))
        .collect();
    let matches = |entry: Entry, item: &DropdownItem| match entry {
        Label(message) => item.label == i18n.text(message).as_ref(),
        Entry::Undo => matches!(item.icon, Some(IconName::Undo)),
        Entry::Redo => matches!(item.icon, Some(IconName::Redo)),
    };
    let mut sections: Vec<Vec<Button>> = Vec::new();
    let mut place = |section: usize, button: Button| {
        if sections.len() <= section {
            sections.resize_with(section + 1, Vec::new);
        }
        sections[section].push(button);
    };
    for slot in SLOTS.iter().filter(|slot| shown(slot)) {
        let found = slot.entries.iter().find_map(|(entry, icon)| {
            let index = offered.iter().position(|(item, _)| matches(*entry, item))?;
            Some((index, *entry, *icon))
        });
        let (entry, icon) = found.map_or(slot.entries[0], |(_, entry, icon)| (entry, icon));
        let (item, source) = match found {
            Some((index, ..)) => {
                let (item, source) = &offered[index];
                (Some((*item).clone()), source.clone())
            }
            None => (None, Source::Folder),
        };
        let label = match (&item, entry) {
            (Some(item), _) => item.label.clone(),
            (None, Label(message)) => i18n.text(message).to_string(),
            (None, Entry::Undo) => i18n.text(Message::Undo).to_string(),
            (None, Entry::Redo) => i18n.text(Message::Redo).to_string(),
        };
        let probe = DropdownItem::new(label.clone(), |_, _| {}).icon(match entry {
            Entry::Undo => IconName::Undo,
            Entry::Redo => IconName::Redo,
            Label(_) => IconName::Ellipsis,
        });
        let section = crate::ui::components::menu_section(&probe, i18n);
        let shortcut = crate::ui::components::dropdown::context_shortcut(
            item.as_ref().unwrap_or(&probe),
            i18n,
            false,
        );
        let message = match entry {
            Label(message) => Some(message),
            _ => None,
        };
        place(
            section,
            Button {
                icon,
                label: label.into(),
                shortcut: shortcut.map(Into::into),
                item: item.filter(|item| !item.is_dimmed),
                source,
                opens: slot.opens,
                destructive: message.is_some_and(|message| DESTRUCTIVE.contains(&message)),
                labelled: false,
                delete: matches!(
                    message,
                    Some(Message::Delete | Message::TrashDeletePermanent)
                ),
            },
        );
    }
    // The entries of one place only, once each: both menus may offer one.
    let mut labels: Vec<&str> = Vec::new();
    for (item, source) in &offered {
        let fixed = SLOTS
            .iter()
            .flat_map(|slot| slot.entries)
            .any(|(entry, _)| matches(*entry, item));
        if fixed || labels.contains(&item.label.as_str()) {
            continue;
        }
        labels.push(&item.label);
        let message = |list: &[Message]| {
            list.iter()
                .any(|message| item.label == i18n.text(*message).as_ref())
        };
        let opens = if item.has_submenu && item.stay_open {
            Opens::Menu(Dropdown::Submenu)
        } else if item.has_submenu && item.on_hover.is_some() {
            Opens::Split
        } else {
            Opens::Action
        };
        place(
            crate::ui::components::menu_section(item, i18n),
            Button {
                icon: item
                    .icon
                    .as_ref()
                    .map_or("icons/ellipsis.svg", IconName::svg_path),
                label: item.label.clone().into(),
                shortcut: crate::ui::components::dropdown::context_shortcut(item, i18n, false)
                    .map(Into::into),
                item: (!item.is_dimmed).then(|| (*item).clone()),
                source: source.clone(),
                opens,
                destructive: message(DESTRUCTIVE),
                labelled: message(LABELLED),
                delete: false,
            },
        );
    }
    let mut entries = Vec::new();
    for section in sections.into_iter().filter(|section| !section.is_empty()) {
        if !entries.is_empty() {
            entries.push(BarEntry::Separator);
        }
        entries.extend(section.into_iter().map(BarEntry::Button));
    }
    entries
}

impl OxydeApp {
    /// Whether this window's panes show the actions bar. A file chooser keeps its own.
    pub(crate) fn action_bar_shown(&self) -> bool {
        self.show_action_bar() && self.chooser.is_none()
    }

    /// Lists the bar of each pane of this window before drawing it. The menus are built
    /// for the active pane: each pane's are built while it stands as the active one.
    pub(super) fn prepare_action_bars(&mut self, cx: &mut Context<Self>) {
        if !self.action_bar_shown() {
            self.action_bars.clear();
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let mut panes = Vec::new();
        self.state.layout.visit_panes(&mut |pane| {
            if !pane.active_tab().is_tool() {
                panes.push(pane.id.clone());
            }
        });
        let mut alive = std::collections::HashSet::new();
        for workspace in self.workspaces() {
            workspace.layout.visit_panes(&mut |pane| {
                alive.insert(pane.id.clone());
            });
        }
        self.action_bars.retain(|pane, _| alive.contains(pane));
        let active = self.state.active_pane_id.clone();
        for pane_id in panes {
            self.state.active_pane_id = pane_id.clone();
            let listed = self.listed_for(&pane_id);
            let large = self
                .state
                .find_pane(&pane_id)
                .is_some_and(|pane| pane.active_tab().selected_paths.len() > LIVE_SELECTION);
            let bar = self.action_bars.entry(pane_id.clone()).or_default();
            if large && bar.listed.is_some() && bar.listed == listed {
                continue;
            }
            let entries = self.list_action_bar(&pane_id, &handle, cx.i18n());
            let bar = self.action_bars.entry(pane_id).or_default();
            bar.entries = entries;
            bar.listed = listed;
        }
        self.state.active_pane_id = active;
    }

    /// The selection's entry the menus act on: the cursor when it is selected, else the
    /// first selected entry the list shows.
    fn action_bar_target(&self, pane_id: &str) -> Option<String> {
        let tab = self.state.find_pane(pane_id)?.active_tab();
        tab.keyboard_cursor
            .clone()
            .filter(|cursor| tab.selected_paths.contains(cursor))
            .or_else(|| tab.selection_snapshot().shown.first().cloned())
    }

    fn listed_for(&self, pane_id: &str) -> Option<Listed> {
        let tab = self.state.find_pane(pane_id)?.active_tab();
        let history = self.history.summary();
        Some(Listed {
            tab: tab.id.clone(),
            path: tab.path.clone(),
            selection: tab.selected_paths.stamp(),
            target: self.action_bar_target(pane_id),
            files: std::sync::Arc::as_ptr(&tab.cached_filtered_files) as usize,
            clipboard: self.clipboard_has_files,
            history: (
                history.undo.is_some(),
                history.redo.is_some(),
                history.undo_blocked.is_some(),
                self.history_operation_in_progress,
            ),
            trash_busy: self.trash_busy,
            cards: tab.view_mode.cards().is_some(),
            shift: self.shift_delete,
        })
    }

    fn list_action_bar(&self, pane_id: &str, handle: &Entity<Self>, i18n: &I18n) -> Vec<BarEntry> {
        let Some(tab) = self.state.find_pane(pane_id).map(|pane| pane.active_tab()) else {
            return Vec::new();
        };
        let selection: Vec<(DropdownItem, Source)> = self
            .action_bar_target(pane_id)
            .and_then(|target| {
                let file = tab.files.iter().find(|file| file.path == target)?;
                let pinned = self
                    .places
                    .pinned_items
                    .iter()
                    .any(|item| paths_match(&item.path, &target));
                let items = crate::ui::components::item_actions(
                    i18n,
                    handle.clone(),
                    file.is_dir,
                    pinned,
                    target.clone(),
                    self,
                );
                Some(
                    items
                        .into_iter()
                        .map(|item| (item, Source::Selection(target.clone())))
                        .collect(),
                )
            })
            .unwrap_or_default();
        let mut folder = crate::ui::components::with_grid_sort(
            crate::ui::components::pane_actions(i18n, handle.clone(), pane_id.to_owned(), self),
            self,
            handle.clone(),
            pane_id,
            i18n,
        );
        // The New menu holds New folder, which the bar also offers directly.
        let has = |items: &[DropdownItem], message| {
            items
                .iter()
                .any(|item| !item.is_dimmed && item.label == i18n.text(message).as_ref())
        };
        if has(&folder, Message::NewItem) && !has(&folder, Message::NewFolder) {
            let (h, pane) = (handle.clone(), pane_id.to_owned());
            folder.push(
                DropdownItem::new(i18n.text(Message::NewFolder).to_string(), move |_, cx| {
                    h.update(cx, |this, cx| this.create_new_folder(&pane, cx));
                })
                .icon(IconName::FolderPlus),
            );
        }
        // Entries the menus offer even where they have no effect.
        let idle: Vec<Message> = [
            (!self.clipboard_has_files, Message::Paste),
            (!self.clipboard_has_files, Message::PasteIntoFolder),
            (tab.files.is_empty(), Message::SelectAll),
        ]
        .into_iter()
        .filter_map(|(idle, message)| idle.then_some(message))
        .collect();
        let without_effect = |item: &mut DropdownItem| {
            if idle
                .iter()
                .any(|message| item.label == i18n.text(*message).as_ref())
            {
                item.is_dimmed = true;
            }
        };
        let mut selection = selection;
        selection
            .iter_mut()
            .for_each(|(item, _)| without_effect(item));
        folder.iter_mut().for_each(without_effect);
        let mut entries = arrange(&selection, &folder, i18n, slot_shown);
        // Shift turns Delete into deleting for good, as the navigation bar showed it.
        if self.shift_delete {
            for entry in &mut entries {
                if let BarEntry::Button(button) = entry {
                    if button.delete && button.item.is_some() {
                        button.icon = "icons/trash-2.svg";
                        button.destructive = true;
                    }
                }
            }
        }
        entries
    }

    /// Opens the menu of `button` under it, or closes it when it is open.
    pub(crate) fn open_action_bar_menu(
        &mut self,
        pane_id: &str,
        button: &Button,
        dropdown: Dropdown,
        owner: SharedString,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.close_menu_owned_by(&owner, cx) {
            return false;
        }
        self.activate_pane(pane_id, cx);
        self.context_menus.clear();
        let selection = match &button.source {
            Source::Selection(target) => Some(target.clone()),
            Source::Folder => None,
        };
        match dropdown {
            Dropdown::OpenWith => {
                let Some(target) = selection else {
                    return false;
                };
                let paths = self.open_with_paths(&target);
                self.show_open_with_dropdown(paths, position, owner, cx);
            }
            Dropdown::New => {
                self.open_new_dropdown(pane_id, position, cx);
                self.mark_menu_owner(owner);
            }
            Dropdown::MoreOptions => {
                let (paths, background) = match selection {
                    Some(target) => (self.context_action_paths(&target), false),
                    None => {
                        let Some(pane) = self.state.find_pane(pane_id) else {
                            return false;
                        };
                        (vec![pane.active_tab().path.clone()], true)
                    }
                };
                self.open_native_dropdown(paths, background, position, cx);
                self.mark_menu_owner(owner);
            }
            // Opened by the entry itself, which cannot run inside this update.
            Dropdown::Submenu => return true,
        }
        cx.notify();
        false
    }

    /// Whether the open root menu is the one of `owner`.
    pub(crate) fn menu_owned_by(&self, owner: &str) -> bool {
        matches!((&self.context_menu_owner, self.context_menus.first()),
            (Some((key, handle)), Some(menu)) if key.as_ref() == owner && std::rc::Rc::ptr_eq(&handle.0, &menu.scroll_handle.0))
    }
}

#[cfg(test)]
#[path = "action_bar/tests/arrange.rs"]
mod tests;
