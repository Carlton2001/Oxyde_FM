//! Context menus of items, panes, tabs and the trash, and their sections.

use super::{dropdown, history_actions, network};
use crate::app::new_link::per_system;
use crate::i18n::{I18n, Message};
use gpui::*;
pub(crate) use grid::grid_menu_items;
pub use grid::with_grid_sort;
use item::oxyde_context_menu_items_raw;

mod grid;
mod item;

/// Menu sections, in Explorer order: navigation, tree, network, item state,
/// clipboard, creation, selection, archives, history, renaming/deletion, sort,
/// information and native Shell actions. Empty sections disappear. Items are
/// recognised by their text, which must name one section only in every language.
const GROUPS: &[&[Message]] = &[
    &[
        Message::OpenFileLocation,
        Message::Open,
        Message::RunAsProgram,
        Message::OpenWith,
        Message::OpenNewTab,
        Message::OpenTerminal,
    ],
    &[Message::ExpandAll, Message::CollapseAll],
    &[
        Message::MapNetworkDrive,
        Message::DisconnectNetworkDrive,
        Message::DisconnectThisNetworkDrive,
    ],
    &[
        Message::MountDiskImage,
        Message::UnmountDiskImage,
        Message::PinQuickAccess,
        Message::CloudKeepOffline,
        Message::CloudMakeOnlineOnly,
        Message::UnpinQuickAccess,
        Message::AddFavorite,
        Message::RemoveFavorite,
        Message::MountDrive,
        Message::UnmountDrive,
        Message::EjectDrive,
        Message::TrashRestore,
        Message::TrashRestoreAll,
    ],
    &[
        Message::Cut,
        Message::Copy,
        Message::Paste,
        Message::PasteLink,
        Message::PasteShortcut,
        Message::PasteIntoFolder,
        Message::CreateLink,
        Message::CreateShortcut,
        Message::CreateDesktopShortcut,
    ],
    &[Message::NewItem, Message::NewFolder, Message::NewFile],
    &[Message::SelectAll, Message::InvertSelection],
    &[
        Message::Compress,
        Message::OpExtractHere,
        Message::OpExtractTo,
    ],
    &[], // Undo/Redo, recognised by their icons.
    &[
        Message::Rename,
        Message::BatchRename,
        Message::BatchSingle,
        Message::Delete,
        Message::TrashDeletePermanent,
        Message::TrashDeleteAll,
        Message::FormatDrive,
    ],
    &[Message::SortBy, Message::FilterBy],
    &[Message::Properties],
    &[Message::MoreOptions],
];
/// The section of Undo and Redo.
const HISTORY: usize = 8;

/// Arranges menu items into those sections.
pub(crate) fn context_menu_sections(
    items: Vec<dropdown::DropdownItem>,
    i18n: &I18n,
) -> Vec<dropdown::DropdownItem> {
    use dropdown::IconName;
    let mut result = Vec::new();
    let mut previous_group = None;
    let mut pending_separator = false;
    for item in items {
        if matches!(item.icon, Some(IconName::Separator)) {
            pending_separator = true;
            continue;
        }
        let group = if matches!(item.icon, Some(IconName::Undo | IconName::Redo)) {
            HISTORY
        } else {
            GROUPS
                .iter()
                .position(|messages| {
                    messages
                        .iter()
                        .any(|message| item.label == i18n.text(*message).as_ref())
                })
                .unwrap_or(GROUPS.len())
        };
        if !result.is_empty() && (pending_separator || previous_group != Some(group)) {
            result.push(dropdown::DropdownItem::separator());
        }
        result.push(item);
        previous_group = Some(group);
        pending_separator = false;
    }
    result
}

/// The native Shell submenu behind More options exists only on Windows.
pub(super) fn without_unavailable_shell_menu(
    items: Vec<dropdown::DropdownItem>,
    i18n: &I18n,
) -> Vec<dropdown::DropdownItem> {
    #[cfg(target_os = "windows")]
    {
        let _ = i18n;
        items
    }
    #[cfg(not(target_os = "windows"))]
    {
        let label = i18n.text(Message::MoreOptions);
        items
            .into_iter()
            .filter(|item| item.label != label.as_ref())
            .collect()
    }
}

/// Starts reading the Windows menu behind More options as the menu opens, when it has
/// that entry, so that it is ready once reached. The read waits for the menu to show.
pub(super) fn prefetch_more_options(
    items: &[dropdown::DropdownItem],
    i18n: &I18n,
    paths: impl FnOnce() -> Vec<String>,
    is_background: bool,
) {
    let label = i18n.text(Message::MoreOptions);
    if items.iter().any(|item| item.label == label.as_ref()) {
        crate::platform::platform().prefetch_native_context_menu(&paths(), is_background, false);
    }
}

/// Actions that write where the menu applies: hidden where nothing can be written.
/// Paste Into Folder writes into the folder clicked, not beside it: its item checks
/// that folder itself, which a folder the user cannot write may hold.
const WRITING_ACTIONS: &[Message] = &[
    Message::Cut,
    Message::Paste,
    Message::PasteLink,
    Message::PasteShortcut,
    Message::CreateLink,
    Message::CreateShortcut,
    Message::NewItem,
    Message::NewFolder,
    Message::NewFile,
    Message::Compress,
    Message::OpExtractHere,
    Message::Rename,
    Message::BatchRename,
    Message::BatchSingle,
    Message::Delete,
    Message::TrashDeletePermanent,
];

/// The actions an administrator can be asked for, where only the user's rights are missing.
const ADMINISTERED_ACTIONS: &[Message] = &[
    Message::Cut,
    Message::Paste,
    Message::PasteLink,
    Message::PasteShortcut,
    Message::CreateLink,
    Message::CreateShortcut,
    Message::NewItem,
    Message::NewFolder,
    Message::NewFile,
    Message::OpExtractHere,
    Message::Rename,
    Message::Delete,
    Message::TrashDeletePermanent,
];

/// With `deletable`, the deletion stays; with `changeable`, the administered actions do.
fn without_writing_actions(
    items: &mut Vec<dropdown::DropdownItem>,
    deletable: bool,
    changeable: bool,
    i18n: &I18n,
) {
    let deletions = [Message::Delete, Message::TrashDeletePermanent];
    items.retain(|item| {
        !WRITING_ACTIONS
            .iter()
            .filter(|message| !(deletable && deletions.contains(message)))
            .filter(|message| !(changeable && ADMINISTERED_ACTIONS.contains(message)))
            .any(|message| item.label == i18n.text(*message).as_ref())
    });
}

/// Hides what reads files where `path` holds none, as a server or a network device: neither a
/// paste nor the Windows menu takes it.
fn without_place_actions(items: &mut Vec<dropdown::DropdownItem>, path: &str, i18n: &I18n) {
    if crate::paths::is_network_place(path) {
        let hidden = [Message::Copy, Message::MoreOptions].map(|message| i18n.text(message));
        items.retain(|item| !hidden.iter().any(|label| item.label == label.as_ref()));
    }
}

/// Hides what needs a path other programs, the archive engine or the Shell can read: a
/// phone has none.
fn without_path_actions(items: &mut Vec<dropdown::DropdownItem>, i18n: &I18n) {
    const PATH_ACTIONS: &[Message] = &[
        Message::CreateLink,
        Message::CreateShortcut,
        Message::PasteLink,
        Message::PasteShortcut,
        Message::OpenWith,
        Message::MountDiskImage,
        Message::PinQuickAccess,
        Message::AddFavorite,
        Message::CopyImage,
        Message::Compress,
        Message::OpExtractHere,
        Message::OpExtractTo,
        Message::BatchRename,
        Message::Properties,
        Message::MoreOptions,
    ];
    items.retain(|item| {
        !PATH_ACTIONS
            .iter()
            .any(|message| item.label == i18n.text(*message).as_ref())
    });
}

/// Only a real folder can be a terminal's working directory: not the trash, a search,
/// the network neighbourhood, a remote URI nor the inside of an archive.
pub(crate) fn is_terminal_folder(path: &str) -> bool {
    std::path::Path::new(path).is_absolute()
        && oxyde_core::utils::archive::split_virtual_path(path).is_none()
}

/// Adds Open in Console after the opening actions, where the system offers it.
pub(crate) fn with_terminal_action(
    items: Vec<dropdown::DropdownItem>,
    h: Entity<crate::app::OxydeApp>,
    path: &str,
    i18n: &I18n,
) -> Vec<dropdown::DropdownItem> {
    if !crate::platform::platform().offers_terminal() || !is_terminal_folder(path) {
        return items;
    }
    let path = path.to_string();
    let action = dropdown::DropdownItem::new(
        i18n.text(Message::OpenTerminal).to_string(),
        move |_, cx| {
            h.update(cx, |this, cx| {
                this.context_menus.clear();
                this.open_terminal(path.clone(), cx);
                cx.notify();
            });
        },
    )
    .icon(dropdown::IconName::Terminal);
    network::insert_after_open(items, vec![action], i18n)
}

fn pane_creation_items(
    i18n: &I18n,
    h_app: Entity<crate::app::OxydeApp>,
    pane_id: String,
) -> Vec<crate::components::dropdown::DropdownItem> {
    use crate::components::dropdown::IconName;

    vec![
        crate::components::dropdown::DropdownItem {
            label: i18n.text(Message::NewFolder).to_string(),
            icon: Some(IconName::FolderPlus),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h_app.clone();
                let p_id = pane_id.clone();
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        this.create_new_folder(&p_id, cx);
                    });
                }
            }),
            on_hover: None,
        },
        crate::components::dropdown::DropdownItem::new(i18n.text(Message::NewFile).to_string(), {
            let h = h_app.clone();
            let p_id = pane_id.clone();
            move |_, app| {
                h.update(app, |this, cx| {
                    this.context_menus.clear();
                    this.create_new_file(&p_id, cx);
                });
            }
        })
        .icon(IconName::FilePlus),
    ]
}

/// Invert selection only where something is selected.
fn pane_context_menu_items_raw(
    i18n: &I18n,
    h_app: Entity<crate::app::OxydeApp>,
    pane_id: String,
    has_selection: bool,
    paste_link: bool,
) -> Vec<dropdown::DropdownItem> {
    use crate::components::dropdown::IconName;

    let invert = has_selection.then(|| {
        let h = h_app.clone();
        let p_id = pane_id.clone();
        dropdown::DropdownItem::new(
            i18n.text(Message::InvertSelection).to_string(),
            move |_, app| h.update(app, |this, cx| this.invert_selection(&p_id, cx)),
        )
        .icon(IconName::SquaresExclude)
    });
    let mut items = vec![
        crate::components::dropdown::DropdownItem {
            label: i18n.text(Message::SelectAll).to_string(),
            icon: Some(IconName::SquaresUnite),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h_app.clone();
                let p_id = pane_id.clone();
                move |_, app| h.update(app, |this, cx| this.select_all(&p_id, cx))
            }),
            on_hover: None,
        },
        crate::components::dropdown::DropdownItem {
            label: i18n.text(Message::Paste).to_string(),
            icon: Some(IconName::ClipboardPaste),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h_app.clone();
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        this.execute_coller(cx);
                    });
                }
            }),
            on_hover: None,
        },
        crate::components::dropdown::DropdownItem {
            label: i18n.text(Message::Properties).to_string(),
            icon: Some(IconName::SlidersHorizontal),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h_app.clone();
                let p_id = pane_id.clone();
                move |window, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        if let Some(pane) = this.state.layout.find_pane(&p_id) {
                            let path = pane.active_tab().path.clone();
                            this.open_file_properties(path, window, cx);
                        }
                        cx.notify();
                    });
                }
            }),
            on_hover: None,
        },
        crate::components::dropdown::DropdownItem {
            label: i18n.text(Message::MoreOptions).to_string(),
            icon: Some(IconName::Ellipsis),
            badge: None,
            stay_open: true,
            has_submenu: true,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new(|_, _| {}),
            on_hover: Some(std::rc::Rc::new({
                let h = h_app.clone();
                let p_id = pane_id.clone();
                move |sub_pos, open_left, app| {
                    h.update(app, |this, cx| {
                        if let Some(pane) = this.state.layout.find_pane(&p_id) {
                            let path = pane.active_tab().path.clone();
                            this.request_native_context_menu(
                                0,
                                vec![path],
                                true,
                                sub_pos,
                                open_left,
                                cx,
                            );
                        }
                    });
                }
            })),
        },
    ];
    if paste_link {
        let h = h_app.clone();
        let label = per_system(Message::PasteLink, Message::PasteShortcut);
        let item = dropdown::DropdownItem::new(i18n.text(label).to_string(), move |_, app| {
            h.update(app, |this, cx| {
                this.context_menus.clear();
                this.paste_links(cx);
            });
        })
        .icon(IconName::Link);
        items.insert(2, item);
    }
    items.splice(1..1, invert);
    without_unavailable_shell_menu(items, i18n)
}

/// A tab's menu, which offers only what can be done.
pub fn tab_context_menu_items(
    i18n: &I18n,
    h_app: Entity<crate::app::OxydeApp>,
    pane_id: String,
    tab_idx: usize,
    tabs_count: usize,
    has_duplicate_tabs: bool,
    can_close_tab: bool,
    can_reopen_closed_tab: bool,
    can_move_to_new_window: bool,
) -> Vec<dropdown::DropdownItem> {
    use crate::app::OxydeApp;
    use crate::workspace::TabSide;
    use dropdown::{DropdownItem, IconName};

    let item = |message: Message,
                icon: IconName,
                run: fn(&mut OxydeApp, &str, usize, &mut Context<OxydeApp>)| {
        let h = h_app.clone();
        let p_id = pane_id.clone();
        DropdownItem::new(i18n.text(message).to_string(), move |_, app| {
            h.update(app, |this, cx| {
                this.context_menus.clear();
                run(this, &p_id, tab_idx, cx);
            });
        })
        .icon(icon)
    };

    let mut items = vec![item(
        Message::DuplicateTab,
        IconName::CopyPlus,
        |this, pane, tab, cx| this.duplicate_tab(pane, tab, cx),
    )];
    if can_move_to_new_window {
        items.push(item(
            Message::MoveTabToNewWindow,
            IconName::ExternalLink,
            |this, pane, tab, cx| this.move_tab_to_new_window(pane, tab, cx),
        ));
    }

    let mut closing = Vec::new();
    if can_close_tab {
        closing.push(item(
            Message::CloseTab,
            IconName::CircleX,
            |this, pane, tab, cx| this.close_tab(pane, tab, cx),
        ));
    }
    if tabs_count > 1 {
        closing.push(item(
            Message::CloseOtherTabs,
            IconName::CopyX,
            |this, pane, tab, cx| this.close_other_tabs(pane, tab, cx),
        ));
    }
    if tab_idx + 1 < tabs_count {
        closing.push(item(
            Message::CloseTabsToRight,
            IconName::ArrowRightToLine,
            |this, pane, tab, cx| this.close_tabs_beside(pane, tab, TabSide::Right, cx),
        ));
    }
    if tab_idx > 0 {
        closing.push(item(
            Message::CloseTabsToLeft,
            IconName::ArrowLeftToLine,
            |this, pane, tab, cx| this.close_tabs_beside(pane, tab, TabSide::Left, cx),
        ));
    }
    if has_duplicate_tabs {
        closing.push(item(
            Message::CloseDuplicateTabs,
            IconName::CopyMinus,
            |this, pane, tab, cx| this.close_duplicate_tabs(pane, tab, cx),
        ));
    }
    closing.extend(reopen_closed_tab_item(i18n, h_app, can_reopen_closed_tab));

    if !closing.is_empty() {
        items.push(DropdownItem::separator());
        items.extend(closing);
    }
    items
}

/// Offered only while a closed tab is remembered.
fn reopen_closed_tab_item(
    i18n: &I18n,
    h_app: Entity<crate::app::OxydeApp>,
    can_reopen_closed_tab: bool,
) -> Option<dropdown::DropdownItem> {
    can_reopen_closed_tab.then(|| {
        dropdown::DropdownItem::new(
            i18n.text(Message::ReopenClosedTab).to_string(),
            move |_, app| {
                h_app.update(app, |this, cx| {
                    this.context_menus.clear();
                    this.reopen_closed_tab(cx);
                });
            },
        )
        .icon(dropdown::IconName::ReopenClosedTab)
    })
}

/// The menu of the tab bar's blank area.
pub fn tab_bar_context_menu_items(
    i18n: &I18n,
    h_app: Entity<crate::app::OxydeApp>,
    pane_id: String,
    can_reopen_closed_tab: bool,
) -> Vec<crate::components::dropdown::DropdownItem> {
    use crate::components::dropdown::IconName;

    vec![crate::components::dropdown::DropdownItem {
        label: i18n.text(Message::NewTab).to_string(),
        icon: Some(IconName::Plus),
        badge: None,
        stay_open: false,
        has_submenu: false,
        is_dimmed: false,
        is_faded: false,
        on_click: std::rc::Rc::new({
            let h = h_app.clone();
            move |_, app| {
                h.update(app, |this, cx| {
                    this.context_menus.clear();
                    this.add_home_tab(&pane_id, cx);
                });
            }
        }),
        on_hover: None,
    }]
    .into_iter()
    .chain(reopen_closed_tab_item(i18n, h_app, can_reopen_closed_tab))
    .collect()
}

pub fn oxyde_context_menu_items(
    i18n: &I18n,
    h: Entity<crate::app::OxydeApp>,
    is_dir: bool,
    is_pinned: bool,
    path: String,
    view: &crate::app::OxydeApp,
) -> Vec<dropdown::DropdownItem> {
    let items = item_actions(i18n, h, is_dir, is_pinned, path.clone(), view, true);
    prefetch_more_options(&items, i18n, || view.context_action_paths(&path), false);
    items
}

/// An item's menu without reading the Windows one ahead, as the actions bar lists it.
/// The bar has no place for the cloud's availability (`cloud` false), which is read from
/// the whole selection.
pub(crate) fn item_actions(
    i18n: &I18n,
    h: Entity<crate::app::OxydeApp>,
    is_dir: bool,
    is_pinned: bool,
    path: String,
    view: &crate::app::OxydeApp,
    cloud: bool,
) -> Vec<dropdown::DropdownItem> {
    // Only a folder can become a drive.
    let mut actions = if is_dir {
        network::network_actions(i18n, h.clone(), &path, false)
    } else {
        Vec::new()
    };
    actions.extend(network::recent_server_action(i18n, h.clone(), &path, view));
    let mut items = network::insert_after_open(
        oxyde_context_menu_items_raw(
            i18n,
            h.clone(),
            is_dir,
            is_pinned,
            path.clone(),
            view,
            cloud,
        ),
        actions,
        i18n,
    );
    // A server or a share by URI has no local file to describe until it is opened.
    if crate::platform::platform().is_remote_uri(&path) {
        let properties = i18n.text(Message::Properties);
        items.retain(|item| item.label != properties.as_ref());
    }
    if crate::platform::platform().is_portable_path(&path) {
        without_path_actions(&mut items, i18n);
    }
    without_place_actions(&mut items, &path, i18n);
    // A terminal has one working directory: like Nautilus, no entry for a multiple selection.
    let in_trash = view
        .state
        .find_pane(&view.state.active_pane_id)
        .is_some_and(|pane| pane.active_tab().path == "trash://");
    if is_dir && !in_trash && view.context_action_count(&path) == 1 {
        items = with_terminal_action(items, h.clone(), &path, i18n);
    }
    // The Recycle Bin's items cannot be undone, as its navigation bar shows.
    if !in_trash && !path.starts_with("trash:") {
        history_actions::insert_menu_items(&mut items, i18n, h, view);
    }
    // The actions apply to the whole selection, which a search spreads over several volumes.
    let selection = view.action_selection(&path);
    let read_only: Vec<&str> = std::iter::once(path.as_str())
        .chain(
            selection
                .iter()
                .flat_map(|paths| paths.iter())
                .map(String::as_str),
        )
        .filter(|item| view.is_read_only_location(&view.state.active_pane_id, item))
        .collect();
    if !read_only.is_empty() {
        let deletable = read_only.iter().all(|item| view.only_deletes(item));
        let changeable = !read_only
            .iter()
            .any(|item| view.refuses_changes(&view.state.active_pane_id, item));
        without_writing_actions(&mut items, deletable, changeable, i18n);
    }
    context_menu_sections(items, i18n)
}

pub fn pane_context_menu_items(
    i18n: &I18n,
    h: Entity<crate::app::OxydeApp>,
    pane_id: String,
    view: &crate::app::OxydeApp,
) -> Vec<dropdown::DropdownItem> {
    let path = view
        .state
        .find_pane(&pane_id)
        .map(|pane| pane.active_tab().path.clone())
        .unwrap_or_default();
    let items = pane_actions(i18n, h, pane_id, view);
    prefetch_more_options(&items, i18n, || vec![path], true);
    items
}

/// A folder's menu without reading the Windows one ahead, as the actions bar lists it.
pub(crate) fn pane_actions(
    i18n: &I18n,
    h: Entity<crate::app::OxydeApp>,
    pane_id: String,
    view: &crate::app::OxydeApp,
) -> Vec<dropdown::DropdownItem> {
    let path = view
        .state
        .find_pane(&pane_id)
        .map(|pane| pane.active_tab().path.as_str())
        .unwrap_or_default();
    if path == "trash://" {
        return context_menu_sections(trash_context_menu_items(i18n, h, None, view), i18n);
    }
    let mut items = network::network_actions(i18n, h.clone(), path, false);
    if path == "__network_vincinity__" {
        let handle = h.clone();
        items.push(
            dropdown::DropdownItem::new(
                i18n.text(Message::Properties).to_string(),
                move |_, cx| {
                    handle.update(cx, |this, cx| {
                        this.context_menus.clear();
                        crate::platform::platform().show_properties_dialog("__network_vincinity__");
                        cx.notify();
                    });
                },
            )
            .icon(dropdown::IconName::SlidersHorizontal),
        );
        history_actions::insert_menu_items(&mut items, i18n, h, view);
        return context_menu_sections(items, i18n);
    }
    if let Some(drive) = view.places.drives.iter().find(|drive| {
        drive.drive_type == "remote"
            && crate::paths::path_within(
                std::path::Path::new(path),
                std::path::Path::new(&drive.path),
            )
    }) {
        items.extend(network::network_actions(i18n, h.clone(), &drive.path, true));
    }
    let read_only = view.is_read_only_location(&pane_id, path);
    // Resolved by the listing off the UI thread: no disk access on a slow share here.
    let in_archive = view
        .state
        .find_pane(&pane_id)
        .is_some_and(|pane| pane.active_tab().archive_root.is_some());
    let changeable = !view.refuses_changes(&pane_id, path);
    if changeable && !path.starts_with("search://") {
        if let Some(menu) = view.new_menu_item(h.clone(), &pane_id, i18n) {
            items.push(menu);
        } else {
            items.extend(pane_creation_items(i18n, h.clone(), pane_id.clone()));
        }
    }
    let has_selection = view
        .state
        .find_pane(&pane_id)
        .is_some_and(|pane| !pane.active_tab().selected_paths.is_empty());
    // As Nautilus and Explorer: only while there is something to paste.
    let paste_link =
        view.clipboard_has_files && !in_archive && crate::app::new_link::linkable(path);
    let dim_paste = view.menu_dims_paste(&pane_id, path);
    items.extend(pane_context_menu_items_raw(
        i18n,
        h.clone(),
        pane_id,
        has_selection,
        paste_link,
    ));
    // As Nautilus, dimmed while there is nothing to paste here (Linux).
    if cfg!(not(target_os = "windows")) && dim_paste {
        for item in &mut items {
            item.is_dimmed |= item.label == i18n.text(Message::Paste).as_ref();
        }
    }
    let mut items = with_terminal_action(items, h.clone(), path, i18n);
    history_actions::insert_menu_items(&mut items, i18n, h, view);
    if path.starts_with("search://") {
        // Duplicates are not selected whole: a copy of each has to stay.
        let whole: &[Message] = if crate::app::duplicate_tab::is_duplicates_path(path) {
            &[Message::SelectAll, Message::InvertSelection]
        } else {
            &[]
        };
        items.retain(|item| {
            ![Message::Paste, Message::Properties, Message::MoreOptions]
                .iter()
                .chain(whole)
                .any(|message| item.label == i18n.text(*message).as_ref())
        });
    } else if in_archive {
        items.retain(|item| item.label != i18n.text(Message::NewFile).as_ref());
    }
    if read_only {
        without_writing_actions(&mut items, false, changeable, i18n);
    }
    if crate::platform::platform().is_portable_path(path) {
        without_path_actions(&mut items, i18n);
    }
    without_place_actions(&mut items, path, i18n);
    context_menu_sections(items, i18n)
}

fn trash_context_menu_items(
    i18n: &I18n,
    handle: Entity<crate::app::OxydeApp>,
    path: Option<String>,
    view: &crate::app::OxydeApp,
) -> Vec<dropdown::DropdownItem> {
    use dropdown::{DropdownItem, IconName};
    let mut items = Vec::new();
    let all = path.is_none();
    if !all {
        let h = handle.clone();
        items.push(
            DropdownItem::new(i18n.text(Message::Cut).to_string(), move |_, cx| {
                h.update(cx, |this, cx| {
                    this.execute_couper(cx);
                    this.context_menus.clear();
                    cx.notify();
                });
            })
            .icon(IconName::Scissors),
        );
    }
    for (label, restore, icon) in [
        (
            if all {
                Message::TrashRestoreAll
            } else {
                Message::TrashRestore
            },
            true,
            IconName::Restore,
        ),
        (
            if all {
                Message::TrashDeleteAll
            } else {
                Message::TrashDeletePermanent
            },
            false,
            IconName::TrashPermanent,
        ),
    ] {
        let h = handle.clone();
        let mut item = DropdownItem::new(i18n.text(label).to_string(), move |_, cx| {
            h.update(cx, |this, cx| {
                this.execute_trash_action(restore, all, cx);
                this.context_menus.clear();
                cx.notify();
            });
        })
        .icon(icon);
        item.is_dimmed = view.trash_busy
            || (all
                && view
                    .state
                    .find_pane(&view.state.active_pane_id)
                    .is_some_and(|pane| pane.active_tab().files.is_empty()));
        items.push(item);
    }
    items.push(DropdownItem::separator());
    items.push(
        DropdownItem::new(
            i18n.text(Message::Properties).to_string(),
            move |window, cx| {
                let path = path.clone().unwrap_or_else(|| "trash://".into());
                handle.update(cx, |this, cx| {
                    this.context_menus.clear();
                    if path == "trash://" {
                        this.open_trash_settings(window, cx);
                        return;
                    }
                    this.open_properties_for_paths(this.context_action_paths(&path), window, cx);
                    cx.notify();
                });
            },
        )
        .icon(IconName::SlidersHorizontal),
    );
    items
}

#[cfg(test)]
#[path = "context_menu/tests/sections.rs"]
mod tests;
