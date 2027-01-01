//! Entries of the Windows menu the user pinned from More options, shown in Oxyde's own
//! context menu, just above it. Only entries Windows gives an identifier (a canonical verb)
//! can be pinned: labels change with the language and the item.
//!
//! The rows show with the menu whenever possible: from the menu read as the button went
//! down, else as they were for the last item of the same kind, until this one is read.

use super::context_menus::{NativeMenuLevel, NativeMenuLoad, NATIVE_MENU_TIMEOUT};
use super::{ContextMenuContent, ContextMenuInstance, OxydeApp};
use crate::components::dropdown::{DropdownItem, RowPin, RowPins};
use crate::i18n::{I18nContext, Message};
use gpui::*;
use oxyde_platform_api::models::{NativeMenu, WinMenuItem};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

/// Kinds of items whose entries are remembered; beyond, all are forgotten.
const REMEMBERED_KINDS: usize = 64;

/// What decides most of a menu's entries: the drive, folders or not, and the extensions.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Kind {
    root: String,
    background: bool,
    several: bool,
    extensions: BTreeSet<Option<String>>,
}

#[derive(Default)]
pub(crate) struct ShellPins {
    remembered: HashMap<Kind, Vec<WinMenuItem>>,
    open: Option<OpenPins>,
}

/// The pinned rows of the context menu shown.
struct OpenPins {
    menu: UniformListScrollHandle,
    paths: Vec<String>,
    background: bool,
    kind: Kind,
    /// The Windows menu they come from, once read.
    session: Option<u64>,
    /// Their place in the menu's items.
    first: usize,
    rows: Vec<Row>,
}

#[derive(Clone)]
struct Row {
    entry: WinMenuItem,
    /// Not for these items after all: dimmed rather than removed under the pointer.
    offered: bool,
}

fn verb(entry: &WinMenuItem) -> &str {
    entry.verb.as_deref().unwrap_or_default()
}

fn same_verb(entry: &WinMenuItem, other: &str) -> bool {
    !other.is_empty() && verb(entry).eq_ignore_ascii_case(other)
}

/// The entry of `verb`, if one only has it.
fn find<'a>(entries: &'a [WinMenuItem], verb: &str) -> Option<&'a WinMenuItem> {
    let mut found = entries.iter().filter(|entry| same_verb(entry, verb));
    let entry = found.next()?;
    found.next().is_none().then_some(entry)
}

/// Rows for the `pinned` verbs, in their order: those `entries` offer, and those `shown`
/// already, dimmed once not offered.
fn rows(pinned: &[String], entries: &[WinMenuItem], shown: &[Row]) -> Vec<Row> {
    let shown_verbs = shown.iter().map(|row| verb(&row.entry).to_owned());
    let mut verbs: Vec<String> = shown_verbs.collect();
    for pin in pinned {
        if !verbs.iter().any(|verb| verb.eq_ignore_ascii_case(pin)) {
            verbs.push(pin.clone());
        }
    }
    verbs
        .iter()
        .filter_map(|verb| match find(entries, verb) {
            Some(entry) => Some(Row {
                entry: entry.clone(),
                offered: true,
            }),
            None => shown
                .iter()
                .find(|row| same_verb(&row.entry, verb))
                .map(|row| Row {
                    entry: row.entry.clone(),
                    offered: false,
                }),
        })
        .collect()
}

impl ShellPins {
    fn of(&self, menu: &UniformListScrollHandle) -> Option<&OpenPins> {
        self.open
            .as_ref()
            .filter(|open| Rc::ptr_eq(&open.menu.0, &menu.0))
    }

    /// Where the pinned rows of `menu` are among its items.
    pub(super) fn places(&self, menu: &UniformListScrollHandle) -> std::ops::Range<usize> {
        self.of(menu)
            .map_or(0..0, |open| open.first..open.first + open.rows.len())
    }

    fn remember(&mut self, kind: Kind, entries: &[WinMenuItem]) {
        if self.remembered.len() >= REMEMBERED_KINDS && !self.remembered.contains_key(&kind) {
            self.remembered.clear();
        }
        let entries = entries.iter().filter(|entry| entry.verb.is_some());
        // Submenus name the item ("Add to x.zip"): asked for again when they open.
        let entries = entries.map(|entry| WinMenuItem {
            children: Vec::new(),
            lazy: None,
            ..entry.clone()
        });
        self.remembered.insert(kind, entries.collect());
    }
}

impl OxydeApp {
    pub(crate) fn is_shell_entry_pinned(&self, verb: &str) -> bool {
        let pinned = &self.config.pinned_shell_entries;
        pinned.iter().any(|pin| pin.eq_ignore_ascii_case(verb))
    }

    /// Pins or unpins; the menus shown keep their rows, the next one follows.
    pub(crate) fn toggle_shell_entry_pin(&mut self, verb: &str, cx: &mut Context<Self>) {
        let pinned = &mut self.config.pinned_shell_entries;
        let before = pinned.len();
        pinned.retain(|pin| !pin.eq_ignore_ascii_case(verb));
        if pinned.len() == before {
            pinned.push(verb.to_owned());
        }
        self.save_preferences(cx);
        cx.notify();
    }

    fn shell_entry_pin(&self, verb: &str, in_main_menu: bool, h: &Entity<Self>) -> RowPin {
        let (h, target) = (h.clone(), verb.to_owned());
        RowPin {
            in_main_menu,
            moves: self.is_shell_entry_pinned(verb) != in_main_menu,
            toggle: Rc::new(move |cx| {
                h.update(cx, |this, cx| this.toggle_shell_entry_pin(&target, cx));
            }),
        }
    }

    /// The pins of a Windows menu's rows: of its entries one identifier names.
    pub(super) fn native_menu_pins(&self, entries: &[WinMenuItem], h: &Entity<Self>) -> RowPins {
        let rows = entries.iter().enumerate();
        rows.filter(|(_, entry)| entry.id >= 0 || entry.has_submenu)
            .filter(|(_, entry)| find(entries, verb(entry)).is_some())
            .map(|(index, entry)| (index, self.shell_entry_pin(verb(entry), false, h)))
            .collect()
    }

    /// The pins of the rows shown in Oxyde's own menu.
    pub(super) fn pinned_row_pins(
        &self,
        menu: &UniformListScrollHandle,
        h: &Entity<Self>,
    ) -> RowPins {
        let Some(open) = self.shell_pins.of(menu) else {
            return RowPins::default();
        };
        let rows = open.rows.iter().enumerate();
        rows.map(|(index, row)| {
            (
                open.first + index,
                self.shell_entry_pin(verb(&row.entry), true, h),
            )
        })
        .collect()
    }

    /// Leaves out of More options what the menu it opens from shows.
    pub(super) fn without_pinned_rows(&self, entries: Vec<WinMenuItem>) -> Vec<WinMenuItem> {
        let root = self.context_menus.first();
        let Some(open) = root.and_then(|menu| self.shell_pins.of(&menu.scroll_handle)) else {
            return entries;
        };
        let shown = |entry: &WinMenuItem| {
            let mut rows = open.rows.iter().filter(|row| row.offered);
            rows.any(|row| same_verb(entry, verb(&row.entry)))
        };
        entries.into_iter().filter(|entry| !shown(entry)).collect()
    }

    fn shell_kind(&self, paths: &[String], background: bool) -> Option<Kind> {
        let first = std::path::Path::new(paths.first()?);
        let root = first.ancestors().last()?.to_string_lossy().into_owned();
        let files = self
            .state
            .find_pane(&self.state.active_pane_id)
            .map(|pane| pane.active_tab().filtered_files())
            .unwrap_or_default();
        // One pass over the folder: a large selection is not looked up path by path.
        let selected: HashSet<&str> = paths.iter().map(String::as_str).collect();
        let shown: HashSet<&str> = files
            .iter()
            .filter(|file| !background && !file.is_dir && selected.contains(file.path.as_str()))
            .map(|file| file.path.as_str())
            .collect();
        let extensions = paths.iter().map(|path| {
            shown.contains(path.as_str()).then(|| {
                std::path::Path::new(path)
                    .extension()
                    .map(|extension| extension.to_string_lossy().to_lowercase())
                    .unwrap_or_default()
            })
        });
        Some(Kind {
            root,
            background,
            several: paths.len() > 1,
            extensions: extensions.collect(),
        })
    }

    /// As [`Self::show_pinned_shell_entries`], for the empty space of the folder shown.
    pub(crate) fn show_pinned_background_entries(&mut self, pane: &str, cx: &mut Context<Self>) {
        let folder = self.state.find_pane(pane).map(|pane| pane.active_tab());
        if let Some(folder) = folder.map(|tab| tab.path.clone()) {
            self.show_pinned_shell_entries(vec![folder], true, cx);
        }
    }

    /// Adds the pinned entries for `paths` to the context menu just opened, above More
    /// options, and has them read again if they are only remembered.
    pub(crate) fn show_pinned_shell_entries(
        &mut self,
        paths: Vec<String>,
        background: bool,
        cx: &mut Context<Self>,
    ) {
        self.shell_pins.open = None;
        if self.config.pinned_shell_entries.is_empty() {
            return;
        }
        let more = cx.i18n().text(Message::MoreOptions);
        let Some((menu, first)) = self.context_menus.first().and_then(|menu| {
            let items = menu.content.items()?;
            let more = items.iter().position(|item| item.label == more.as_ref())?;
            Some((menu.scroll_handle.clone(), more))
        }) else {
            return;
        };
        let Some(kind) = self.shell_kind(&paths, background) else {
            return;
        };
        let opened = Instant::now();
        let ready = crate::platform::platform().ready_native_context_menu(&paths, background);
        self.shell_pins.open = Some(OpenPins {
            menu: menu.clone(),
            paths: paths.clone(),
            background,
            kind: kind.clone(),
            session: None,
            first,
            rows: Vec::new(),
        });
        if let Some(ready) = ready {
            log::debug!("Pinned entries: read before the menu opened");
            self.fill_pinned_rows(Some(ready), cx);
            return;
        }
        if let Some(remembered) = self.shell_pins.remembered.get(&kind).cloned() {
            log::debug!("Pinned entries: remembered from the last item of this kind");
            self.set_pinned_rows(&remembered, cx);
        }
        let Some(load) = NativeMenuLoad::start() else {
            return;
        };
        let timer = cx.background_executor().timer(NATIVE_MENU_TIMEOUT);
        cx.spawn(async move |this, cx| {
            let task = tokio::task::spawn_blocking(move || {
                let _load = load;
                crate::platform::platform().early_native_context_menu(&paths, background)
            });
            let read = match futures::future::select(task, timer).await {
                futures::future::Either::Left((Ok(Ok(read)), _)) => read,
                _ => None,
            };
            log::debug!("Pinned entries: read in {:?}", opened.elapsed());
            let _ = this.update(cx, |this, cx| {
                if this.shell_pins.of(&menu).is_some() {
                    this.fill_pinned_rows(read, cx);
                }
            });
        })
        .detach();
    }

    /// The Windows menu of the items came, or `None` if it did not.
    fn fill_pinned_rows(&mut self, read: Option<NativeMenu>, cx: &mut Context<Self>) {
        let entries = match (&mut self.shell_pins.open, read) {
            (Some(open), Some(read)) => {
                open.session = Some(read.session);
                let kind = open.kind.clone();
                self.shell_pins.remember(kind, &read.items);
                read.items
            }
            _ => Vec::new(),
        };
        self.set_pinned_rows(&entries, cx);
    }

    fn set_pinned_rows(&mut self, entries: &[WinMenuItem], cx: &mut Context<Self>) {
        let Some(h) = self.handle.clone() else {
            return;
        };
        let entries = self.without_own_commands(entries.to_vec(), cx.i18n());
        let Some(open) = &mut self.shell_pins.open else {
            return;
        };
        let shown = open.rows.len();
        open.rows = rows(&self.config.pinned_shell_entries, &entries, &open.rows);
        let items: Vec<_> = open.rows.iter().map(|row| row_item(row, &h)).collect();
        let Some(menu) = self
            .context_menus
            .first_mut()
            .filter(|menu| Rc::ptr_eq(&menu.scroll_handle.0, &open.menu.0))
        else {
            return;
        };
        let added = items.len() - shown;
        if let Some(hovered) = &mut menu.hovered_item {
            if *hovered >= open.first + shown {
                *hovered += added;
            }
        }
        if let ContextMenuContent::Items(all) = &mut menu.content {
            all.splice(open.first..open.first + shown, items);
        }
        cx.notify();
    }

    fn run_pinned_shell_entry(&mut self, pin: &str, cx: &mut Context<Self>) {
        let Some(open) = &self.shell_pins.open else {
            return;
        };
        let Some(row) = open.rows.iter().find(|row| same_verb(&row.entry, pin)) else {
            return;
        };
        let (paths, background, entry) = (open.paths.clone(), open.background, row.entry.clone());
        if let Some(session) = open.session {
            self.execute_native_context_menu_item(paths, entry, background, session, false, cx);
            return;
        }
        // Clicked before its menu was read, which a click then waits for.
        let (target, pin) = (paths.clone(), pin.to_owned());
        let wait = move |this: &mut Self, cx: &mut Context<Self>| {
            this.run_pinned_entry_once_read(target, background, pin, cx)
        };
        if !self.show_shortcut_target(&paths, &entry, background, wait.clone(), cx) {
            wait(self, cx);
        }
    }

    fn run_pinned_entry_once_read(
        &mut self,
        paths: Vec<String>,
        background: bool,
        pin: String,
        cx: &mut Context<Self>,
    ) {
        let gone = cx.i18n().text(Message::NativeMenuEntryGone).to_string();
        self.context_menus.clear();
        self.run_native_menu_action(
            paths,
            None,
            true,
            move |paths| {
                let platform = crate::platform::platform();
                let menu = platform.native_context_menu_items(paths, background)?;
                let entry = find(&menu.items, &pin).ok_or(gone)?;
                platform.execute_native_context_menu_item(paths, entry, background, menu.session)
            },
            cx,
        );
    }

    fn open_pinned_shell_submenu(
        &mut self,
        pin: &str,
        position: Point<Pixels>,
        open_left: bool,
        cx: &mut Context<Self>,
    ) {
        let level = NativeMenuLevel::Pinned(pin.to_owned());
        let shown = self.context_menus.get(1).is_some_and(|menu| {
            matches!(&menu.content, ContextMenuContent::NativeItems { level: shown, .. } if *shown == level)
        });
        let Some(open) = self.shell_pins.open.as_ref().filter(|_| !shown) else {
            return;
        };
        let entry = open.rows.iter().find(|row| same_verb(&row.entry, pin));
        let children = entry.map_or(&[][..], |row| &row.entry.children);
        let (paths, background) = (open.paths.clone(), open.background);
        let Some(session) = open.session.filter(|_| !children.is_empty()) else {
            self.load_native_menu(1, (paths, background), level, position, open_left, cx);
            return;
        };
        let content = ContextMenuContent::NativeItems {
            path: paths,
            is_background: background,
            items: children.to_vec(),
            session,
            level,
        };
        self.context_menus.truncate(1);
        self.context_menus.push(ContextMenuInstance {
            shortcuts: false,
            native_bounds: None,
            position,
            content,
            scroll_handle: UniformListScrollHandle::new(),
            width: px(0.0),
            open_left,
            hovered_item: None,
            native_request_id: None,
            open_up: false,
        });
        cx.notify();
    }

    /// Loads the Windows extensions ahead for a user who pinned some, once Oxyde has started.
    pub(super) fn warm_pinned_shell_entries(&self, cx: &mut Context<Self>) {
        if self.config.pinned_shell_entries.is_empty() {
            return;
        }
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(2))
                .await;
            crate::platform::platform().warm_native_context_menu();
        })
        .detach();
    }
}

/// The entry of `pin` in the Windows menu of `paths`: its session and submenu.
pub(super) fn read_submenu(
    paths: &[String],
    background: bool,
    pin: &str,
) -> Result<(u64, Vec<WinMenuItem>), String> {
    let platform = crate::platform::platform();
    let menu = platform.native_context_menu_items(paths, background)?;
    let entry = find(&menu.items, pin);
    match entry.and_then(|entry| entry.lazy) {
        Some(lazy) => platform
            .native_context_submenu_items(menu.session, lazy)
            .map(|items| (menu.session, items)),
        None => Ok((
            menu.session,
            entry.map_or(Vec::new(), |entry| entry.children.clone()),
        )),
    }
}

fn row_item(row: &Row, h: &Entity<OxydeApp>) -> DropdownItem {
    let entry = &row.entry;
    let (click, pin) = (h.clone(), verb(entry).to_owned());
    let mut item = DropdownItem::new(entry.label.clone(), move |_, cx| {
        click.update(cx, |this, cx| this.run_pinned_shell_entry(&pin, cx));
    });
    item.icon = super::context_menus::native_entry_icon(entry);
    item.is_dimmed = !row.offered;
    if entry.has_submenu {
        let (h, pin) = (h.clone(), verb(entry).to_owned());
        item.on_click = Rc::new(|_, _| {});
        item = item
            .stay_open(true)
            .has_submenu(true)
            .on_hover(move |position, open_left, cx| {
                h.update(cx, |this, cx| {
                    this.open_pinned_shell_submenu(&pin, position, open_left, cx)
                });
            });
    }
    item
}

#[cfg(test)]
#[path = "shell_pins/tests/rows.rs"]
mod tests;
