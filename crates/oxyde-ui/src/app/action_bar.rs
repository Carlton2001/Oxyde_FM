//! The actions bar: the active pane's context menus laid out as a bar above the panes,
//! below the title bar. It lists the selection's menu and the folder's together; each
//! command keeps its place, greyed where neither offers it or where it has no effect.
use super::{ContextMenuContent, ContextMenuInstance, OxydeApp};
use crate::components::dropdown::{DropdownItem, IconName};
use crate::i18n::{I18n, I18nContext, Message};
use crate::paths::paths_match;
use gpui::*;

/// Selections up to this size are listed again at each frame. A larger one is listed
/// again only when the selection, the folder or the history change: listing it copies it.
const LIVE_SELECTION: usize = 512;

/// The bar's size, chosen in the settings; small is the navigation bar's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum ActionBarSize {
    #[default]
    Small,
    Medium,
    Large,
}

impl ActionBarSize {
    pub(crate) const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub(crate) fn from_config(value: u8) -> Self {
        match value {
            1 => Self::Medium,
            2 => Self::Large,
            _ => Self::Small,
        }
    }

    pub(crate) fn to_config(self) -> u8 {
        match self {
            Self::Small => 0,
            Self::Medium => 1,
            Self::Large => 2,
        }
    }

    /// Every measure of the bar is the small one's times this.
    pub(crate) fn scale(self) -> f32 {
        match self {
            Self::Small => 1.0,
            Self::Medium => 1.25,
            Self::Large => 1.5,
        }
    }

    pub(crate) fn label(self) -> Message {
        match self {
            Self::Small => Message::SettingsActionBarSmall,
            Self::Medium => Message::SettingsActionBarMedium,
            Self::Large => Message::SettingsActionBarLarge,
        }
    }
}

/// What a place stands for: a menu entry by its label, or the history entries, whose
/// labels name their operation.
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
    /// Runs its entry; a chevron beside it opens a menu of related entries.
    Split(Dropdown),
}

/// The menus a button opens, each by its own way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Dropdown {
    /// The New menu, or the folder's creation entries where it has none.
    New,
    MoreOptions,
    /// The entry's own submenu, alone at its root (Copy, Sort by, Filter by).
    Submenu,
    /// The button's related entries (Paste into folder).
    Related,
}

/// A place of the bar, greyed where its action has no effect.
struct Slot {
    /// Places of one group sit together, between separators.
    group: u8,
    /// The entries it stands for, each with its icon; the first names it when none is
    /// offered.
    entries: &'static [(Entry, &'static str)],
    opens: Opens,
    /// Entries its menu or chevron lists.
    related: &'static [Message],
    /// Shows its name beside its icon.
    labelled: bool,
}

const fn slot(group: u8, entries: &'static [(Entry, &'static str)]) -> Slot {
    Slot {
        group,
        entries,
        opens: Opens::Action,
        related: &[],
        labelled: false,
    }
}

const fn menu(group: u8, entries: &'static [(Entry, &'static str)], dropdown: Dropdown) -> Slot {
    Slot {
        group,
        entries,
        opens: Opens::Menu(dropdown),
        related: &[],
        labelled: false,
    }
}

use Entry::Label;

/// The bar's places, in their order.
const SLOTS: &[Slot] = &[
    slot(0, &[(Entry::Undo, "icons/undo-2.svg")]),
    slot(0, &[(Entry::Redo, "icons/redo-2.svg")]),
    Slot {
        group: 1,
        entries: &[(Label(Message::NewItem), "icons/circle-plus.svg")],
        opens: Opens::Menu(Dropdown::New),
        related: &[Message::NewFolder, Message::NewFile],
        labelled: true,
    },
    slot(2, &[(Label(Message::Cut), "icons/scissors.svg")]),
    Slot {
        group: 2,
        entries: &[(Label(Message::Copy), "icons/copy.svg")],
        opens: Opens::Split(Dropdown::Submenu),
        related: &[],
        labelled: false,
    },
    Slot {
        group: 2,
        entries: &[(Label(Message::Paste), "icons/clipboard-paste.svg")],
        opens: Opens::Split(Dropdown::Related),
        related: &[Message::PasteIntoFolder],
        labelled: false,
    },
    slot(
        3,
        &[
            (Label(Message::Rename), "icons/pencil.svg"),
            (Label(Message::BatchRename), "icons/pencil.svg"),
        ],
    ),
    slot(
        3,
        &[
            (Label(Message::Delete), "icons/trash.svg"),
            (Label(Message::TrashDeletePermanent), "icons/trash-off.svg"),
        ],
    ),
    slot(4, &[(Label(Message::Compress), "icons/archive.svg")]),
    slot(
        4,
        &[(
            Label(Message::OpExtractHere),
            "icons/archive-arrow-down.svg",
        )],
    ),
    slot(
        4,
        &[(Label(Message::OpExtractTo), "icons/folder-input.svg")],
    ),
    slot(5, &[(Label(Message::SelectAll), "icons/squares-unite.svg")]),
    slot(
        5,
        &[(Label(Message::InvertSelection), "icons/squares-exclude.svg")],
    ),
    menu(
        5,
        &[(Label(Message::SortBy), "icons/list-ordered.svg")],
        Dropdown::Submenu,
    ),
    menu(
        5,
        &[(Label(Message::FilterBy), "icons/funnel.svg")],
        Dropdown::Submenu,
    ),
    slot(6, &[(Label(Message::OpenTerminal), "icons/terminal.svg")]),
    slot(
        6,
        &[(Label(Message::Properties), "icons/sliders-horizontal.svg")],
    ),
    menu(
        6,
        &[(Label(Message::MoreOptions), "icons/ellipsis-vertical.svg")],
        Dropdown::MoreOptions,
    ),
];

/// Places shown on this system only: the menus never offer the others here.
fn slot_shown(slot: &Slot) -> bool {
    match slot.entries[0].0 {
        Label(Message::MoreOptions) => cfg!(target_os = "windows"),
        Label(Message::OpenTerminal) => crate::platform::platform().offers_terminal(),
        _ => true,
    }
}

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
    /// The related entries offered here, for its menu or chevron.
    pub(crate) related: Vec<DropdownItem>,
    pub(crate) source: Source,
    pub(crate) opens: Opens,
    pub(crate) destructive: bool,
    pub(crate) labelled: bool,
    /// Delete, whose tooltip follows Shift.
    pub(crate) delete: bool,
}

impl Button {
    /// Whether the button itself acts: New also opens the folder's creation entries.
    pub(crate) fn acts(&self) -> bool {
        self.item.is_some()
            || (self.opens == Opens::Menu(Dropdown::New) && !self.related.is_empty())
    }

    /// Whether its chevron opens anything.
    pub(crate) fn chevron_acts(&self) -> bool {
        match self.opens {
            Opens::Split(Dropdown::Related) => !self.related.is_empty(),
            Opens::Split(_) => self.item.is_some(),
            _ => false,
        }
    }
}

#[derive(Clone)]
pub(crate) enum BarEntry {
    Button(Box<Button>),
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
    clipboard: (bool, bool),
    history: (bool, bool, bool, bool),
    trash_busy: bool,
    cards: bool,
    shift: bool,
    /// The labels' language, and which drives delete for good.
    language: String,
    delete_policy: u64,
}

/// A window's bar, kept from frame to frame with its scroll.
#[derive(Default)]
pub(crate) struct ActionBar {
    pub(crate) entries: Vec<BarEntry>,
    pub(crate) scroll: ScrollHandle,
    listed: Option<Listed>,
}

/// Lays out the entries of the selection's menu and of the folder's as the bar's
/// buttons, the selection's first, with a separator between groups.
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
    let find = |entry: Entry| {
        offered.iter().find(|(item, _)| match entry {
            Label(message) => item.label == i18n.text(message).as_ref(),
            Entry::Undo => matches!(item.icon, Some(IconName::Undo)),
            Entry::Redo => matches!(item.icon, Some(IconName::Redo)),
        })
    };
    let mut entries = Vec::new();
    let mut group = None;
    for slot in SLOTS.iter().filter(|slot| shown(slot)) {
        if group.is_some_and(|group| group != slot.group) {
            entries.push(BarEntry::Separator);
        }
        group = Some(slot.group);
        let found = slot
            .entries
            .iter()
            .find_map(|(entry, icon)| Some((find(*entry)?, *entry, *icon)));
        let (entry, icon) = found.map_or(slot.entries[0], |(_, entry, icon)| (entry, icon));
        let (item, source) = match found {
            Some(((item, source), ..)) => (Some((*item).clone()), source.clone()),
            None => (None, Source::Folder),
        };
        let label = match (&item, entry) {
            (Some(item), _) if !slot.labelled => item.label.clone(),
            (_, Label(message)) => i18n.text(message).to_string(),
            (_, Entry::Undo) => i18n.text(Message::Undo).to_string(),
            (_, Entry::Redo) => i18n.text(Message::Redo).to_string(),
        };
        let probe = DropdownItem::new(label.clone(), |_, _| {}).icon(match entry {
            Entry::Undo => IconName::Undo,
            Entry::Redo => IconName::Redo,
            Label(_) => IconName::Ellipsis,
        });
        let shortcut = crate::components::dropdown::context_shortcut(
            item.as_ref().unwrap_or(&probe),
            i18n,
            false,
        );
        let related = slot
            .related
            .iter()
            .filter_map(|message| find(Label(*message)))
            .filter(|(item, _)| !item.is_dimmed)
            .map(|(item, _)| (*item).clone())
            .collect();
        let message = match entry {
            Label(message) => Some(message),
            _ => None,
        };
        entries.push(BarEntry::Button(Box::new(Button {
            icon,
            label: label.into(),
            shortcut: shortcut.map(Into::into),
            item: item.filter(|item| !item.is_dimmed),
            related,
            source,
            opens: slot.opens,
            destructive: message == Some(Message::TrashDeletePermanent),
            labelled: slot.labelled,
            delete: matches!(
                message,
                Some(Message::Delete | Message::TrashDeletePermanent)
            ),
        })));
    }
    entries
}

impl OxydeApp {
    /// The scale of the bar and of the sidebar's rail and toolbar, which follow it:
    /// 1 where the bar does not show.
    pub(crate) fn action_bar_scale(&self) -> f32 {
        if self.action_bar_shown() {
            self.action_bar_size().scale()
        } else {
            1.0
        }
    }

    /// The height the bar takes from the panes, in logical pixels.
    pub(crate) fn action_bar_height(&self) -> f32 {
        if !self.action_bar_shown() {
            return 0.0;
        }
        let height = crate::style::NAV_BAR_HEIGHT.0 * self.action_bar_size().scale();
        crate::scale::rem_pixels(rems(height)).as_f32()
    }

    /// Whether this window shows the actions bar. A file chooser keeps its own.
    pub(crate) fn action_bar_shown(&self) -> bool {
        self.show_action_bar() && self.chooser.is_none()
    }

    /// Lists the window's bar for its active pane before drawing it.
    pub(super) fn prepare_action_bar(&mut self, cx: &mut Context<Self>) {
        if !self.action_bar_shown() {
            self.action_bar.entries.clear();
            self.action_bar.listed = None;
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let pane_id = self.state.active_pane_id.clone();
        let listed = self.listed_for(&pane_id);
        let large = self
            .state
            .find_pane(&pane_id)
            .is_some_and(|pane| pane.active_tab().selected_paths.len() > LIVE_SELECTION);
        if large && listed.is_some() && self.action_bar.listed == listed {
            return;
        }
        self.action_bar.entries = self.list_action_bar(&pane_id, &handle, cx.i18n());
        self.action_bar.listed = listed;
    }

    /// The selection's entry the menus act on: the cursor when it is selected, else the
    /// first selected entry the list shows.
    fn action_bar_target(&self, pane_id: &str) -> Option<String> {
        let tab = self.state.find_pane(pane_id)?.active_tab();
        tab.keyboard_cursor
            .clone()
            .filter(|cursor| tab.selects_shown(cursor))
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
            clipboard: (self.clipboard_has_files, self.clipboard_has_image),
            history: (
                history.undo.is_some(),
                history.redo.is_some(),
                history.undo_blocked.is_some(),
                self.history_operation_in_progress,
            ),
            trash_busy: self.trash_busy,
            cards: tab.view_mode.cards().is_some(),
            shift: self.shift_delete,
            language: self.config.language.clone(),
            delete_policy: self.trash_delete_policy.changes(),
        })
    }

    fn list_action_bar(&self, pane_id: &str, handle: &Entity<Self>, i18n: &I18n) -> Vec<BarEntry> {
        let Some(tab) = self.state.find_pane(pane_id).map(|pane| pane.active_tab()) else {
            return Vec::new();
        };
        let selection: Vec<(DropdownItem, Source)> = self
            .action_bar_target(pane_id)
            .and_then(|target| {
                let file = match tab.position_of(&target) {
                    Some(index) => &tab.filtered_files()[index],
                    None => tab.files.iter().find(|file| file.path == target)?,
                };
                let pinned = self
                    .places
                    .pinned_items
                    .iter()
                    .any(|item| paths_match(&item.path, &target));
                let items = crate::components::item_actions(
                    i18n,
                    handle.clone(),
                    file.is_dir,
                    pinned,
                    target.clone(),
                    self,
                    false,
                );
                Some(
                    items
                        .into_iter()
                        .map(|item| (item, Source::Selection(target.clone())))
                        .collect(),
                )
            })
            .unwrap_or_default();
        let mut folder =
            crate::components::pane_actions(i18n, handle.clone(), pane_id.to_owned(), self);
        // Sort by and Filter by, which the grid's menus offer, in every view here. The
        // network neighbourhood filters nothing, as its headers show.
        let kinds = [
            (Message::SortBy, super::GridMenuKind::Sort, true),
            (
                Message::FilterBy,
                super::GridMenuKind::Filters,
                tab.path != "__network_vincinity__",
            ),
        ];
        for (label, kind, offered) in kinds {
            if offered {
                let (h, pane) = (handle.clone(), pane_id.to_owned());
                folder.push(
                    DropdownItem::new(i18n.text(label).to_string(), |_, _| {})
                        .stay_open(true)
                        .has_submenu(true)
                        .on_hover(move |position, open_left, cx| {
                            h.update(cx, |this, cx| {
                                this.open_grid_menu(kind, &pane, position, open_left, cx)
                            });
                        }),
                );
            }
        }
        // Entries the menus offer even where they have no effect.
        let idle: Vec<Message> = [
            (!self.offers_paste(pane_id, &tab.path), Message::Paste),
            (
                !self.clipboard_has_files && !self.clipboard_has_image,
                Message::PasteIntoFolder,
            ),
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
        // Shift, or a place without a Recycle Bin, turns Delete into deleting for good,
        // as the navigation bar shows it.
        if self.shift_delete || self.pane_delete_is_permanent(pane_id) {
            for entry in &mut entries {
                if let BarEntry::Button(button) = entry {
                    if button.delete && button.item.is_some() {
                        button.icon = "icons/trash-off.svg";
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
            Dropdown::New if button.item.is_some() => {
                self.open_new_dropdown(pane_id, position, cx);
                self.mark_menu_owner(owner);
            }
            // The folder's creation entries, where it has no New menu.
            Dropdown::New | Dropdown::Related => {
                self.context_menus.push(ContextMenuInstance {
                    shortcuts: false,
                    native_bounds: None,
                    position,
                    content: ContextMenuContent::Items(button.related.clone()),
                    scroll_handle: UniformListScrollHandle::new(),
                    width: px(0.0),
                    open_left: false,
                    hovered_item: None,
                    native_request_id: None,
                    open_up: false,
                });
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
