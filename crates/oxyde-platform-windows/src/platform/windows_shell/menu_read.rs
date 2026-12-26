//! Reads a Shell menu filled by `QueryContextMenu` into plain entries: labels, canonical
//! verbs, Windows bitmaps and submenus, without the commands Oxyde offers itself.
//!
//! Extensions fill a submenu when it opens (`WM_INITMENUPOPUP`). A late reader asks each one
//! once and does not wait: a submenu still empty is kept as `WinMenuItem::lazy`, to fill when
//! it opens, as File Explorer's menu does, and one that was slow to fill before is not even
//! asked. An eager reader reads every submenu as it stands once asked.

use super::{canonical_verb, new_menu};
use crate::models::{MenuIcon, WinMenuItem};
use std::time::{Duration, Instant};
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::UI::Shell::{IContextMenu, IContextMenu2, IContextMenu3};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMenuItemCount, GetMenuItemInfoW, HMENU, MENUITEMINFOW, MFS_DISABLED, MFT_BITMAP,
    MFT_SEPARATOR, MIIM_BITMAP, MIIM_CHECKMARKS, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING,
    MIIM_SUBMENU, WM_INITMENUPOPUP,
};

/// Submenu depth and entry limits: some extensions add very long lists.
const MAX_DEPTH: usize = 4;
const MAX_ITEMS: usize = 400;
/// A submenu that took this long to fill when asked is noted (`Reader::slow`).
const SLOW_SUBMENU: Duration = Duration::from_millis(100);

/// Commands Oxyde's own menu already offers, and Windows 11's favorite files
/// (`pintohomefile`), which Explorer's Home shows and Oxyde does not.
/// Oxyde's are found in longer verbs too, such as `copyaspath`.
const OWN_VERBS: [&str; 9] = [
    "cut",
    "copy",
    "paste",
    "delete",
    "rename",
    "properties",
    "open",
    "pintohome",
    "unpinfromhome",
];

pub(super) struct Options<'a> {
    /// Only the top-level submenu with this canonical verb.
    pub(super) only_popup: Option<&'a str>,
    /// Only commands that can run; a submenu left without one goes.
    pub(super) enabled_only: bool,
    pub(super) icons: bool,
    /// Keeps submenus still empty once asked to fill for later, and does not ask those
    /// `defer` names.
    pub(super) late: bool,
    pub(super) defer: &'a dyn Fn(&str) -> bool,
}

impl Options<'_> {
    pub(super) const EAGER: Options<'static> = Options {
        only_popup: None,
        enabled_only: false,
        icons: false,
        late: false,
        defer: &|_| false,
    };
}

/// A submenu left to fill when it opens.
#[derive(Clone, Copy)]
pub(super) struct Lazy {
    pub(super) menu: HMENU,
    /// Its position in its parent, for `WM_INITMENUPOPUP`.
    pub(super) position: u32,
    pub(super) depth: usize,
}

pub(super) struct Reader<'a> {
    menu: &'a IContextMenu,
    options: Options<'a>,
    budget: usize,
    /// The number of the first submenu found here among those of the session.
    first_lazy: usize,
    pub(super) lazy: Vec<Lazy>,
    /// Labels of submenus that took `SLOW_SUBMENU` or longer to fill.
    pub(super) slow: Vec<String>,
}

impl<'a> Reader<'a> {
    pub(super) fn new(menu: &'a IContextMenu, options: Options<'a>, first_lazy: usize) -> Self {
        Self {
            menu,
            options,
            budget: MAX_ITEMS,
            first_lazy,
            lazy: Vec::new(),
            slow: Vec::new(),
        }
    }

    pub(super) fn read_menu(&mut self, menu: HMENU, depth: usize) -> Vec<WinMenuItem> {
        let count = item_count(menu);
        let mut items: Vec<WinMenuItem> = Vec::new();
        for position in 0..u32::try_from(count).unwrap_or(0) {
            if self.budget == 0 {
                break;
            }
            let Some(item) = self.read_item(menu, position, depth) else {
                continue;
            };
            // An extension refilling its submenu can add the same command twice.
            if !item.has_submenu && items.iter().any(|seen| seen.id == item.id) {
                continue;
            }
            self.budget -= 1;
            items.push(item);
        }
        drop_twins(&mut items);
        items
    }

    fn read_item(&mut self, menu: HMENU, position: u32, depth: usize) -> Option<WinMenuItem> {
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE
                | MIIM_STATE
                | MIIM_ID
                | MIIM_SUBMENU
                | MIIM_STRING
                | MIIM_BITMAP
                | MIIM_CHECKMARKS,
            ..Default::default()
        };
        // Without a buffer, the first call gives the text's length.
        unsafe { GetMenuItemInfoW(menu, position, true, &mut info) }.ok()?;
        if info.fType.0 & (MFT_SEPARATOR.0 | MFT_BITMAP.0) != 0 {
            return None;
        }
        let mut text = vec![0u16; info.cch as usize + 1];
        info.dwTypeData = PWSTR(text.as_mut_ptr());
        info.cch += 1;
        unsafe { GetMenuItemInfoW(menu, position, true, &mut info) }.ok()?;
        let length = text
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(text.len());
        let label = new_menu::clean_label(&String::from_utf16_lossy(&text[..length]));
        // An owner-drawn entry without text cannot be shown.
        if label.is_empty() || label == "-" {
            return None;
        }

        let submenu = info.hSubMenu;
        let has_submenu = !submenu.is_invalid();
        // A popup's own ID can carry a canonical verb ("openas" for Open with).
        let verb = canonical_verb(self.menu, info.wID);
        if let Some(expected) = self.options.only_popup.filter(|_| depth == 0) {
            if !has_submenu
                || !verb
                    .as_deref()
                    .is_some_and(|verb| verb.eq_ignore_ascii_case(expected))
            {
                return None;
            }
        }
        let id = if has_submenu { -1 } else { info.wID as i32 };
        if self.options.enabled_only
            && (info.fState.0 & MFS_DISABLED.0 != 0
                || (!has_submenu && !(1..=0x7FFF).contains(&info.wID)))
        {
            return None;
        }
        // "Open in Oxyde" (`windows_folder_handler/menu.rs`) means nothing inside Oxyde,
        // and Oxyde's menu has its own Open With, submenu included, and Open in Terminal.
        if verb.as_deref().is_some_and(|verb| {
            verb.eq_ignore_ascii_case("Oxyde")
                || verb.eq_ignore_ascii_case("openas")
                || super::super::windows_terminal::is_open_terminal_verb(verb)
        }) {
            return None;
        }
        let is_new_menu = has_submenu && new_menu::new_label(label.trim());
        if !has_submenu && !is_new_menu {
            if let Some(verb) = &verb {
                let verb = verb.to_lowercase();
                // Where the target of a shortcut is, which Oxyde's menu does not tell.
                if verb != "opencontaining" && OWN_VERBS.iter().any(|own| verb.contains(own)) {
                    return None;
                }
            }
        }
        let verb = verb.or_else(|| is_new_menu.then(|| "new".to_owned()));
        let icon = if self.options.icons {
            bitmap_icon(info.hbmpItem).or_else(|| bitmap_icon(info.hbmpUnchecked))
        } else {
            None
        };

        let (children, lazy) = if has_submenu {
            self.read_submenu(submenu, position, depth, &label)?
        } else {
            (Vec::new(), None)
        };
        Some(WinMenuItem {
            id,
            label,
            verb,
            has_submenu,
            is_folder_sharing_command: false,
            children,
            icon,
            lazy,
        })
    }

    fn read_submenu(
        &mut self,
        submenu: HMENU,
        position: u32,
        depth: usize,
        label: &str,
    ) -> Option<(Vec<WinMenuItem>, Option<u32>)> {
        if depth + 1 >= MAX_DEPTH {
            return None;
        }
        let late = self.options.late;
        let settled = !(late && (self.options.defer)(label)) && {
            let asked = Instant::now();
            ask_to_fill(self.menu, submenu, position);
            if asked.elapsed() >= SLOW_SUBMENU {
                self.slow.push(label.to_owned());
            }
            has_text(submenu)
        };
        if late && !settled {
            self.lazy.push(Lazy {
                menu: submenu,
                position,
                depth: depth + 1,
            });
            let index = self.first_lazy + self.lazy.len() - 1;
            return Some((Vec::new(), u32::try_from(index).ok()));
        }
        let children = self.read_menu(submenu, depth + 1);
        // Other snapshots keep empty popups as Windows lists them; `sharing.rs` handles
        // the background's empty one. A late read has none: an empty submenu there only
        // holds entries Oxyde cannot show.
        if children.is_empty() && (self.options.enabled_only || late) {
            return None;
        }
        Some((children, None))
    }
}

/// Leaves out the commands an extension adds twice, as OneDrive does: once as modern entries
/// named by a GUID, kept since a pin can name them, and once as older ones without a verb.
fn drop_twins(items: &mut Vec<WinMenuItem>) {
    let twin = |index: usize, item: &WinMenuItem| {
        items.iter().enumerate().any(|(other_index, other)| {
            other_index != index
                && !other.has_submenu
                && other.label == item.label
                && match (&item.verb, &other.verb) {
                    (Some(verb), Some(other)) => {
                        other_index < index && verb.eq_ignore_ascii_case(other)
                    }
                    (None, Some(other)) => other.starts_with('{'),
                    _ => false,
                }
        })
    };
    let twins: Vec<bool> = items
        .iter()
        .enumerate()
        .map(|(index, item)| !item.has_submenu && twin(index, item))
        .collect();
    let mut twins = twins.into_iter();
    items.retain(|_| !twins.next().unwrap_or(false));
}

/// Lets the extension fill `submenu`, at `position` in its parent.
pub(super) fn ask_to_fill(menu: &IContextMenu, submenu: HMENU, position: u32) {
    let _ = forward_menu_message(
        menu,
        WM_INITMENUPOPUP,
        WPARAM(submenu.0 as usize),
        LPARAM(position as isize),
    );
}

/// Hands a menu message to the extension, which may fill submenus or draw entries with it.
pub(super) fn forward_menu_message(
    menu: &IContextMenu,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    if let Ok(menu) = menu.cast::<IContextMenu3>() {
        let mut result = LRESULT(0);
        return unsafe { menu.HandleMenuMsg2(message, wparam, lparam, Some(&mut result)) }
            .ok()
            .map(|()| result);
    }
    let menu = menu.cast::<IContextMenu2>().ok()?;
    unsafe { menu.HandleMenuMsg(message, wparam, lparam) }
        .ok()
        .map(|()| LRESULT(0))
}

/// Entries of any kind in `menu`; -1 if it is not a menu.
pub(super) fn item_count(menu: HMENU) -> i32 {
    unsafe { GetMenuItemCount(Some(menu)) }
}

/// Whether `menu` has an entry with text or a submenu, rather than nothing or a blank
/// placeholder while its extension fills it.
pub(super) fn has_text(menu: HMENU) -> bool {
    (0..u32::try_from(item_count(menu)).unwrap_or(0)).any(|position| {
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STRING | MIIM_SUBMENU,
            ..Default::default()
        };
        unsafe { GetMenuItemInfoW(menu, position, true, &mut info) }.is_ok()
            && info.fType.0 & MFT_SEPARATOR.0 == 0
            && (info.cch > 0 || !info.hSubMenu.is_invalid())
    })
}

/// `HBMMENU_*` values (-1 to 11) name system images or an owner-drawn icon, not bitmaps.
fn bitmap_icon(bitmap: HBITMAP) -> Option<MenuIcon> {
    if (-1..=11).contains(&(bitmap.0 as isize)) {
        return None;
    }
    let pixels = new_menu::bitmap_image(bitmap)?;
    MenuIcon::new(pixels.width(), pixels.height(), pixels.into_raw())
}

#[cfg(test)]
#[path = "tests/menu_read.rs"]
mod tests;
