use crate::app::{OxydeApp, PlaceList};
use crate::components::dropdown::{DropdownItem, IconName};
use crate::i18n::{I18n, Message};
use crate::platform::DriveActions;
use crate::workspace::SidebarItem;
use gpui::*;

// ── Per-item right-click menus ───────────────────────────────────────────────

/// The menu of a pinned or favorite folder, whose removal takes it out of `list`.
fn pinned_context_menu_raw(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
    list: PlaceList,
) -> Vec<DropdownItem> {
    vec![
        DropdownItem {
            label: i18n.text(Message::Open).to_string(),
            icon: Some(IconName::FolderOpen),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h.clone();
                let p = path.clone();
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        let id = this.state.active_pane_id.clone();
                        this.navigate_to(&id, p.clone(), cx);
                    });
                }
            }),
            on_hover: None,
        },
        DropdownItem {
            label: i18n.text(Message::OpenNewTab).to_string(),
            icon: Some(IconName::RectangleHorizontalPlus),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h.clone();
                let p = path.clone();
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        let id = this.state.active_pane_id.clone();
                        this.add_tab(&id, p.clone(), false, cx);
                    });
                }
            }),
            on_hover: None,
        },
        removal(i18n, h.clone(), path.clone(), list),
        DropdownItem {
            label: i18n.text(Message::Properties).to_string(),
            icon: Some(IconName::SlidersHorizontal),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h.clone();
                let p = path.clone();
                move |window, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        if p == "trash://" {
                            this.open_trash_settings(window, cx);
                            return;
                        }
                        this.open_file_properties(p.clone(), window, cx);
                    });
                }
            }),
            on_hover: None,
        },
    ]
}

/// Takes the folder out of the pinned folders or the favorites.
fn removal(i18n: &I18n, h: Entity<OxydeApp>, path: String, list: PlaceList) -> DropdownItem {
    let (message, icon) = match list {
        PlaceList::Pinned => (Message::UnpinQuickAccess, IconName::PinOff),
        PlaceList::Favorites => (Message::RemoveFavorite, IconName::StarOff),
    };
    DropdownItem::new(i18n.text(message).to_string(), move |_, app| {
        h.update(app, |this, cx| {
            this.context_menus.clear();
            match list {
                PlaceList::Pinned => this.change_pinned(path.clone(), true, cx),
                PlaceList::Favorites => this.change_favorites(vec![path.clone()], true, cx),
            }
            cx.notify();
        });
    })
    .icon(icon)
}

/// Adds the folder to the favorites, or removes it.
fn favorite_toggle(i18n: &I18n, h: Entity<OxydeApp>, path: String, favorite: bool) -> DropdownItem {
    let (message, icon) = if favorite {
        (Message::RemoveFavorite, IconName::StarOff)
    } else {
        (Message::AddFavorite, IconName::Star)
    };
    DropdownItem::new(i18n.text(message).to_string(), move |_, app| {
        h.update(app, |this, cx| {
            this.context_menus.clear();
            this.change_favorites(vec![path.clone()], favorite, cx);
        });
    })
    .icon(icon)
}

fn location_context_menu_raw(i18n: &I18n, h: Entity<OxydeApp>, path: String) -> Vec<DropdownItem> {
    vec![
        DropdownItem {
            label: i18n.text(Message::Open).to_string(),
            icon: Some(IconName::FolderOpen),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h.clone();
                let p = path.clone();
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        let id = this.state.active_pane_id.clone();
                        this.navigate_to(&id, p.clone(), cx);
                    });
                }
            }),
            on_hover: None,
        },
        DropdownItem {
            label: i18n.text(Message::Properties).to_string(),
            icon: Some(IconName::SlidersHorizontal),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h.clone();
                let p = path.clone();
                move |window, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        if p == "trash://" {
                            this.open_trash_settings(window, cx);
                            return;
                        }
                        this.open_file_properties(p.clone(), window, cx);
                    });
                }
            }),
            on_hover: None,
        },
    ]
}

/// `nameable`: the volume can take a name of the user's in Oxyde.
fn drive_context_menu_raw(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
    actions: DriveActions,
    nameable: bool,
) -> Vec<DropdownItem> {
    let mut items = vec![
        DropdownItem {
            label: i18n.text(Message::Open).to_string(),
            icon: Some(IconName::FolderOpen),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h.clone();
                let p = path.clone();
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        let id = this.state.active_pane_id.clone();
                        this.navigate_to(&id, p.clone(), cx);
                    });
                }
            }),
            on_hover: None,
        },
        DropdownItem {
            label: i18n.text(Message::OpenNewTab).to_string(),
            icon: Some(IconName::RectangleHorizontalPlus),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h.clone();
                let p = path.clone();
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        let id = this.state.active_pane_id.clone();
                        this.add_tab(&id, p.clone(), false, cx);
                    });
                }
            }),
            on_hover: None,
        },
    ];
    // Unmounting and ejection follow the tree actions, as in Explorer.
    let release = |message, icon, eject| {
        let h = h.clone();
        let path = path.clone();
        DropdownItem {
            label: i18n.text(message).to_string(),
            icon: Some(icon),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new(move |_, app| {
                h.update(app, |this, cx| this.release_drive(path.clone(), eject, cx));
            }),
            on_hover: None,
        }
    };
    let mut releases: Vec<_> = [
        actions
            .unmount
            .then(|| release(Message::UnmountDrive, IconName::Eject, false)),
        actions
            .eject
            .then(|| release(Message::EjectDrive, IconName::Unplug, true)),
    ]
    .into_iter()
    .flatten()
    .collect();
    // As Explorer: no folder holds a drive, its shortcut goes to the Desktop.
    if cfg!(target_os = "windows") {
        let h = h.clone();
        let path = path.clone();
        releases.push(
            DropdownItem::new(
                i18n.text(Message::CreateDesktopShortcut).to_string(),
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        this.create_desktop_shortcut(&path, cx);
                    });
                },
            )
            .icon(IconName::Link),
        );
    }
    if nameable {
        let h = h.clone();
        let path = path.clone();
        releases.push(
            DropdownItem::new(
                i18n.text(Message::Rename).to_string(),
                move |window, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        this.begin_volume_rename(path.clone(), window, cx);
                    });
                },
            )
            .icon(IconName::Pencil),
        );
    }
    // Last before Properties, as in Nautilus, since it erases the volume.
    if actions.format {
        let h = h.clone();
        let path = path.clone();
        releases.push(
            DropdownItem::new(
                i18n.text(Message::FormatDrive).to_string(),
                move |_, app| {
                    h.update(app, |this, cx| this.format_drive(path.clone(), cx));
                },
            )
            .icon(IconName::HardDrive),
        );
    }
    items.extend(sidebar_tree_actions(i18n, h, path, None));
    let index = items
        .iter()
        .position(|item| item.label == i18n.text(Message::Properties).as_ref())
        .unwrap_or(items.len());
    items.splice(index..index, releases);
    items
}

/// Whether a folder of the tree is pinned and whether it is a favorite, for the
/// entries that add it or take it out.
#[derive(Clone, Copy)]
pub(super) struct FolderMarks {
    pub(super) pinned: bool,
    pub(super) favorite: bool,
}

fn directory_context_menu_raw(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
    marks: FolderMarks,
) -> Vec<DropdownItem> {
    let mut items = open_items(i18n, h.clone(), path.clone());
    items.extend(sidebar_tree_actions(i18n, h, path, Some(marks)));
    items
}

fn open_items(i18n: &I18n, h: Entity<OxydeApp>, path: String) -> Vec<DropdownItem> {
    vec![
        DropdownItem {
            label: i18n.text(Message::Open).to_string(),
            icon: Some(IconName::FolderOpen),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h.clone();
                let p = path.clone();
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        let id = this.state.active_pane_id.clone();
                        this.navigate_to(&id, p.clone(), cx);
                    });
                }
            }),
            on_hover: None,
        },
        DropdownItem {
            label: i18n.text(Message::OpenNewTab).to_string(),
            icon: Some(IconName::RectangleHorizontalPlus),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new({
                let h = h.clone();
                let p = path.clone();
                move |_, app| {
                    h.update(app, |this, cx| {
                        this.context_menus.clear();
                        let id = this.state.active_pane_id.clone();
                        this.add_tab(&id, p.clone(), false, cx);
                    });
                }
            }),
            on_hover: None,
        },
    ]
}

/// `folder` tells a folder, with its marks, from a drive.
fn sidebar_tree_actions(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
    folder: Option<FolderMarks>,
) -> Vec<DropdownItem> {
    let mut items = Vec::new();
    for (message, icon, expand) in [
        (Message::ExpandAll, IconName::ChevronDown, true),
        (Message::CollapseAll, IconName::ChevronUp, false),
    ] {
        let h_action = h.clone();
        let path_action = path.clone();
        items.push(DropdownItem {
            label: i18n.text(message).to_string(),
            icon: Some(icon),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new(move |_, app| {
                h_action.update(app, |this, cx| {
                    this.context_menus.clear();
                    if expand {
                        this.expand_all_sidebar_path(path_action.clone(), cx);
                    } else {
                        this.cancel_sidebar_bulk_expands(&path_action);
                        this.state
                            .collapse_all_sidebar_path(&this.places, path_action.clone());
                        this.reconcile_watchers(cx);
                        cx.notify();
                    }
                })
            }),
            on_hover: None,
        });
    }
    if let Some(FolderMarks { pinned, favorite }) = folder {
        let path_pin = path.clone();
        let h_pin = h.clone();
        // As in the file list: a pinned folder offers to unpin it.
        items.push(DropdownItem {
            label: i18n
                .text(if pinned {
                    Message::UnpinQuickAccess
                } else {
                    Message::PinQuickAccess
                })
                .to_string(),
            icon: Some(if pinned {
                IconName::PinOff
            } else {
                IconName::Pin
            }),
            badge: None,
            stay_open: false,
            has_submenu: false,
            is_dimmed: false,
            is_faded: false,
            on_click: std::rc::Rc::new(move |_, app| {
                h_pin.update(app, |this, cx| {
                    this.context_menus.clear();
                    this.change_pinned(path_pin.clone(), pinned, cx);
                    cx.notify();
                })
            }),
            on_hover: None,
        });
        if crate::app::favorites_eligible(&path, false) {
            items.push(favorite_toggle(i18n, h.clone(), path.clone(), favorite));
        }
    }
    let p = path.clone();
    let h_prop = h.clone();
    items.push(DropdownItem {
        label: i18n.text(Message::Properties).to_string(),
        icon: Some(IconName::SlidersHorizontal),
        badge: None,
        stay_open: false,
        has_submenu: false,
        is_dimmed: false,
        is_faded: false,
        on_click: std::rc::Rc::new(move |window, app| {
            h_prop.update(app, |this, cx| {
                this.context_menus.clear();
                if p == "trash://" {
                    this.open_trash_settings(window, cx);
                    return;
                }
                this.open_file_properties(p.clone(), window, cx);
            })
        }),
        on_hover: None,
    });
    let p = path.clone();
    items.push(DropdownItem {
        label: i18n.text(Message::MoreOptions).to_string(),
        icon: Some(IconName::Ellipsis),
        badge: None,
        stay_open: true,
        has_submenu: true,
        is_dimmed: false,
        is_faded: false,
        on_click: std::rc::Rc::new(|_, _| {}),
        on_hover: Some(std::rc::Rc::new(move |pos, left, app| {
            h.update(app, |this, cx| {
                this.request_native_context_menu(0, vec![p.clone()], false, pos, left, cx);
            })
        })),
    });
    let items = super::super::without_unavailable_shell_menu(items, i18n);
    super::super::prefetch_more_options(&items, i18n, || vec![path], false);
    items
}

pub(super) fn pinned_context_menu(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
) -> Vec<DropdownItem> {
    place_context_menu(i18n, h, path, PlaceList::Pinned)
}

/// The pinned folders' menu, which removes from the favorites; a missing folder's
/// offers only that.
pub(super) fn favorite_context_menu(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
    missing: bool,
) -> Vec<DropdownItem> {
    if missing {
        return vec![removal(i18n, h, path, PlaceList::Favorites)];
    }
    place_context_menu(i18n, h, path, PlaceList::Favorites)
}

fn place_context_menu(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
    list: PlaceList,
) -> Vec<DropdownItem> {
    let actions = super::super::network::network_actions(i18n, h.clone(), &path, false);
    let items = super::super::network::insert_after_open(
        pinned_context_menu_raw(i18n, h.clone(), path.clone(), list),
        actions,
        i18n,
    );
    let items = super::super::with_terminal_action(items, h, &path, i18n);
    super::super::context_menu_sections(items, i18n)
}

pub(super) fn location_context_menu(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
) -> Vec<DropdownItem> {
    let actions = super::super::network::network_actions(i18n, h.clone(), &path, false);
    let items = super::super::network::insert_after_open(
        location_context_menu_raw(i18n, h.clone(), path.clone()),
        actions,
        i18n,
    );
    let items = super::super::with_terminal_action(items, h, &path, i18n);
    super::super::context_menu_sections(items, i18n)
}

pub(super) fn drive_context_menu(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
    releases: DriveActions,
    is_remote: bool,
    nameable: bool,
) -> Vec<DropdownItem> {
    let actions = super::super::network::network_actions(i18n, h.clone(), &path, is_remote);
    let items = super::super::network::insert_after_open(
        drive_context_menu_raw(i18n, h.clone(), path.clone(), releases, nameable),
        actions,
        i18n,
    );
    let items = super::super::with_terminal_action(items, h, &path, i18n);
    super::super::context_menu_sections(items, i18n)
}

/// The drive's menu, with « Unmount disk image » when an image Oxyde mounted backs it.
pub(super) fn drive_menu_with_image(
    cx: &App,
    h: Entity<OxydeApp>,
    path: String,
    mut releases: DriveActions,
    is_remote: bool,
) -> Vec<DropdownItem> {
    use crate::i18n::I18nContext;
    if crate::platform::platform().is_portable_path(&path) {
        return portable_context_menu(cx.i18n(), h, path);
    }
    let nameable = h.read(cx).volume_can_be_named(&path);
    let whole = unfolds_whole(&path);
    // Where the drive unmounts itself (Linux), its Unmount already releases the image. On
    // Windows, ejecting an image's drive is unmounting it: a single entry does it.
    let own_release = releases.unmount || releases.eject && !cfg!(target_os = "windows");
    let image = (!own_release)
        .then(|| h.read(cx).mounted_image_for_drive(&path))
        .flatten();
    releases.eject &= image.is_none();
    let mut items = drive_context_menu(
        cx.i18n(),
        h.clone(),
        path.clone(),
        releases,
        is_remote,
        nameable,
    );
    if !whole {
        items = without_unfolding(items, cx.i18n());
    }
    let locked = (h.read(cx).places.drives.iter()).any(|drive| drive.path == path && drive.locked);
    if locked {
        let h = h.clone();
        let unlock = DropdownItem::new(
            cx.i18n().text(Message::ArchivePasswordUnlock).to_string(),
            move |_, cx| h.update(cx, |this, cx| this.unlock_drive(&path, cx)),
        )
        .icon(IconName::Key);
        items = super::super::context_menu_sections(
            super::super::network::insert_after_open(items, vec![unlock], cx.i18n()),
            cx.i18n(),
        );
    }
    let Some(image) = image else { return items };
    let action = DropdownItem::new(
        cx.i18n().text(Message::UnmountDiskImage).to_string(),
        move |_, cx| {
            h.update(cx, |this, cx| {
                this.change_disk_image(image.clone(), true, None, cx)
            });
        },
    )
    .icon(IconName::Eject);
    super::super::context_menu_sections(
        super::super::network::insert_after_open(items, vec![action], cx.i18n()),
        cx.i18n(),
    )
}

/// An unmounted volume's menu, as Nautilus's: opening mounts it first. Properties
/// come from what the system knows of the volume without mounting it.
pub(super) fn volume_context_menu(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    volume: &crate::platform::UnmountedVolume,
) -> Vec<DropdownItem> {
    use crate::app::AfterMount;
    let mount = |message: Message, icon, then| {
        let h = h.clone();
        let id = volume.id.clone();
        DropdownItem::new(i18n.text(message).to_string(), move |_, app| {
            h.update(app, |this, cx| this.mount_volume(id.clone(), then, cx));
        })
        .icon(icon)
    };
    let mut items = vec![
        mount(Message::Open, IconName::FolderOpen, AfterMount::Open),
        mount(
            Message::OpenNewTab,
            IconName::RectangleHorizontalPlus,
            AfterMount::NewTab,
        ),
    ];
    // Windows mounts no phone: it is there, and waits to be unlocked.
    if volume.locked {
        items.push(mount(
            Message::ArchivePasswordUnlock,
            IconName::Key,
            AfterMount::Stay,
        ));
    } else if !crate::platform::platform().is_portable_path(&volume.id) {
        items.push(mount(Message::MountDrive, IconName::Plug, AfterMount::Stay));
    }
    let actions = crate::platform::platform()
        .volumes()
        .actions(&volume.as_drive());
    if actions.format {
        let h = h.clone();
        let id = volume.id.clone();
        items.push(
            DropdownItem::new(
                i18n.text(Message::FormatDrive).to_string(),
                move |_, app| {
                    h.update(app, |this, cx| this.format_unmounted_volume(id.clone(), cx));
                },
            )
            .icon(IconName::HardDrive),
        );
    }
    // Nothing is known of a phone before it is mounted.
    if !volume.portable {
        let id = volume.id.clone();
        items.push(
            DropdownItem::new(
                i18n.text(Message::Properties).to_string(),
                move |window, app| {
                    h.update(app, |this, cx| {
                        this.open_volume_properties(id.clone(), window, cx)
                    });
                },
            )
            .icon(IconName::SlidersHorizontal),
        );
    }
    super::super::context_menu_sections(items, i18n)
}

/// The parent of the distributions is no folder: it has no properties or shell menu.
pub(super) fn linux_context_menu(i18n: &I18n, h: Entity<OxydeApp>) -> Vec<DropdownItem> {
    super::super::context_menu_sections(
        open_items(i18n, h, crate::platform::WSL_ROOT.to_string()),
        i18n,
    )
}

/// A phone and its folders only open: they have no path the Shell or a pin could take,
/// and unfolding them all would read the whole phone.
fn portable_context_menu(i18n: &I18n, h: Entity<OxydeApp>, path: String) -> Vec<DropdownItem> {
    super::super::context_menu_sections(open_items(i18n, h, path), i18n)
}

/// Whether « Expand all » may read everything under `path`: a phone answers file by file.
fn unfolds_whole(path: &str) -> bool {
    !crate::platform::platform().lists_file_by_file(std::path::Path::new(path))
}

pub(super) fn without_unfolding(items: Vec<DropdownItem>, i18n: &I18n) -> Vec<DropdownItem> {
    let [expand, collapse] =
        [Message::ExpandAll, Message::CollapseAll].map(|message| i18n.text(message));
    let kept = items
        .into_iter()
        .filter(|item| item.label != expand.as_ref() && item.label != collapse.as_ref())
        .collect();
    // Sectioned again, so that no empty section remains.
    super::super::context_menu_sections(kept, i18n)
}

pub(super) fn directory_context_menu(
    i18n: &I18n,
    h: Entity<OxydeApp>,
    path: String,
    marks: FolderMarks,
) -> Vec<DropdownItem> {
    if crate::platform::platform().is_portable_path(&path) {
        return portable_context_menu(i18n, h, path);
    }
    let actions = super::super::network::network_actions(i18n, h.clone(), &path, false);
    let items = super::super::network::insert_after_open(
        directory_context_menu_raw(i18n, h.clone(), path.clone(), marks),
        actions,
        i18n,
    );
    let items = super::super::with_terminal_action(items, h, &path, i18n);
    if !unfolds_whole(&path) {
        return without_unfolding(items, i18n);
    }
    super::super::context_menu_sections(items, i18n)
}

/// The menu a right click opens on `item`, which Menu and Shift+F10 open from the
/// keyboard too; None for the entries that have none.
fn item_menu(item: &SidebarItem, h: Entity<OxydeApp>, cx: &App) -> Option<Vec<DropdownItem>> {
    use crate::i18n::I18nContext;
    use crate::paths::paths_match;
    let i18n = cx.i18n();
    Some(match item {
        SidebarItem::Pinned { item } | SidebarItem::CloudRoot { item } => {
            let pinned = h
                .read(cx)
                .places
                .pinned_items
                .iter()
                .any(|pinned| paths_match(&pinned.path, &item.path));
            if pinned {
                pinned_context_menu(i18n, h, item.path.clone())
            } else {
                location_context_menu(i18n, h, item.path.clone())
            }
        }
        SidebarItem::Favorite { item, missing } => {
            favorite_context_menu(i18n, h, item.path.clone(), *missing)
        }
        SidebarItem::Drive { drive, .. } => drive_menu_with_image(
            cx,
            h,
            drive.path.clone(),
            crate::platform::platform().volumes().actions(drive),
            drive.drive_type == "remote",
        ),
        SidebarItem::Directory { node, .. } => {
            let app = h.read(cx);
            let marks = FolderMarks {
                pinned: app
                    .places
                    .pinned_items
                    .iter()
                    .any(|item| paths_match(&item.path, &node.path)),
                favorite: app.is_favorite(&node.path),
            };
            directory_context_menu(i18n, h, node.path.clone(), marks)
        }
        SidebarItem::Linux { .. } => linux_context_menu(i18n, h),
        SidebarItem::Volume { volume } => volume_context_menu(i18n, h, volume),
        _ => return None,
    })
}

/// Opens `item`'s menu at `position`; the entry becomes the sidebar's selected one,
/// except a favorite, which the folder shown keeps.
pub(crate) fn open_item_menu(
    item: &SidebarItem,
    h: Entity<OxydeApp>,
    position: Point<Pixels>,
    cx: &mut App,
) {
    use crate::app::{ContextMenuContent, ContextMenuInstance};
    let Some(items) = item_menu(item, h.clone(), cx) else {
        return;
    };
    let selected = match item {
        SidebarItem::Pinned { item } | SidebarItem::CloudRoot { item } => Some(item.path.clone()),
        SidebarItem::Drive { drive, .. } => Some(drive.path.clone()),
        SidebarItem::Directory { node, .. } => Some(node.path.clone()),
        SidebarItem::Linux { .. } => Some(crate::platform::WSL_ROOT.to_string()),
        _ => None,
    };
    let scroll_handle = UniformListScrollHandle::new();
    h.update(cx, |this, cx| {
        let shell_target = selected.clone();
        if let Some(path) = selected {
            this.sidebar_selected_path = Some(path);
        }
        this.mark_sidebar_menu(item, &scroll_handle);
        this.context_menus.clear();
        this.context_menus.push(ContextMenuInstance {
            shortcuts: false,
            native_bounds: None,
            position,
            content: ContextMenuContent::Items(items),
            scroll_handle,
            width: px(0.0),
            open_left: false,
            hovered_item: None,
            native_request_id: None,
            open_up: false,
        });
        if let Some(path) = shell_target {
            this.show_pinned_shell_entries(vec![path], false, cx);
        }
        cx.notify();
    });
}
