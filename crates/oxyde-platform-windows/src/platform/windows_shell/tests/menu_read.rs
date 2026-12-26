use super::*;
use std::cell::Cell;
use windows::core::{implement, HRESULT, PSTR};
use windows::Win32::UI::Shell::{
    IContextMenu2, IContextMenu2_Impl, IContextMenu_Impl, CMINVOKECOMMANDINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, MF_POPUP, MF_SEPARATOR, MF_STRING,
};

/// A submenu's handle, the entries added when it is asked to fill, and the time taken.
type Fill = (isize, Vec<(u32, &'static str)>, Duration);

/// Fills submenus as their extension would on `WM_INITMENUPOPUP`, and names commands by
/// canonical verb.
#[implement(IContextMenu2)]
struct Extension {
    fills: Vec<Fill>,
    verbs: Vec<(u32, &'static str)>,
    asked: Cell<usize>,
}

impl IContextMenu_Impl for Extension_Impl {
    fn QueryContextMenu(&self, _: HMENU, _: u32, _: u32, _: u32, _: u32) -> HRESULT {
        HRESULT(0)
    }
    fn InvokeCommand(&self, _: *const CMINVOKECOMMANDINFO) -> windows::core::Result<()> {
        Ok(())
    }
    fn GetCommandString(
        &self,
        offset: usize,
        _: u32,
        _: *const u32,
        name: PSTR,
        size: u32,
    ) -> windows::core::Result<()> {
        let verb = self
            .verbs
            .iter()
            .find(|(id, _)| *id as usize == offset + 1)
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        let bytes = verb.1.as_bytes();
        assert!(bytes.len() < size as usize);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), name.0, bytes.len());
            *name.0.add(bytes.len()) = 0;
        }
        Ok(())
    }
}

impl IContextMenu2_Impl for Extension_Impl {
    fn HandleMenuMsg(&self, message: u32, wparam: WPARAM, _: LPARAM) -> windows::core::Result<()> {
        assert_eq!(message, WM_INITMENUPOPUP);
        self.asked.set(self.asked.get() + 1);
        if let Some((_, entries, took)) = self
            .fills
            .iter()
            .find(|(menu, ..)| *menu == wparam.0 as isize)
        {
            std::thread::sleep(*took);
            if item_count(HMENU(wparam.0 as _)) == 0 {
                for (id, label) in entries {
                    add(HMENU(wparam.0 as _), *id, label);
                }
            }
        }
        Ok(())
    }
}

fn add(menu: HMENU, id: u32, label: &str) {
    let label: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
    unsafe {
        AppendMenuW(
            menu,
            MF_STRING,
            id as usize,
            windows::core::PCWSTR(label.as_ptr()),
        )
    }
    .unwrap();
}

fn add_submenu(menu: HMENU, label: &str) -> HMENU {
    let submenu = unsafe { CreatePopupMenu() }.unwrap();
    let label: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
    unsafe {
        AppendMenuW(
            menu,
            MF_POPUP,
            submenu.0 as usize,
            windows::core::PCWSTR(label.as_ptr()),
        )
    }
    .unwrap();
    submenu
}

struct Menu(HMENU);

impl Drop for Menu {
    fn drop(&mut self) {
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

/// A menu with a command, a submenu filled when asked (after `took`) and one never filled.
fn menu(took: Duration) -> (Menu, IContextMenu) {
    let top = Menu(unsafe { CreatePopupMenu() }.unwrap());
    add(top.0, 5, "&Run\tCtrl+R");
    let open_with = add_submenu(top.0, "Open &with");
    add_submenu(top.0, "Give access to");
    let extension: IContextMenu2 = Extension {
        fills: vec![(open_with.0 as isize, vec![(7, "Notepad")], took)],
        verbs: Vec::new(),
        asked: Cell::new(0),
    }
    .into();
    (top, extension.cast().unwrap())
}

fn late<'a>(defer: &'a dyn Fn(&str) -> bool) -> Options<'a> {
    Options {
        late: true,
        defer,
        ..Options::EAGER
    }
}

fn labels(items: &[WinMenuItem]) -> Vec<(&str, Option<u32>, usize)> {
    items
        .iter()
        .map(|item| (item.label.as_str(), item.lazy, item.children.len()))
        .collect()
}

#[test]
fn a_late_read_keeps_an_empty_submenu_for_when_it_opens() {
    let (top, extension) = menu(Duration::ZERO);
    let mut reader = Reader::new(&extension, late(&|_| false), 3);
    let items = reader.read_menu(top.0, 0);
    assert_eq!(
        labels(&items),
        [
            ("Run", None, 0),
            ("Open with", None, 1),
            ("Give access to", Some(3), 0)
        ]
    );
    assert_eq!(items[1].children[0].label, "Notepad");
    assert_eq!(items[1].id, -1);
    assert_eq!(reader.lazy.len(), 1);
    assert_eq!(reader.lazy[0].position, 2);
    assert_eq!(reader.lazy[0].depth, 1);
    assert!(reader.slow.is_empty());
}

#[test]
fn an_eager_read_lists_empty_submenus_as_windows_does() {
    let (top, extension) = menu(Duration::ZERO);
    let mut reader = Reader::new(&extension, Options::EAGER, 0);
    let items = reader.read_menu(top.0, 0);
    assert_eq!(
        labels(&items),
        [
            ("Run", None, 0),
            ("Open with", None, 1),
            ("Give access to", None, 0)
        ]
    );
    assert!(reader.lazy.is_empty());
}

#[test]
fn a_slow_submenu_is_noted_then_not_asked_again() {
    let (top, extension) = menu(SLOW_SUBMENU + Duration::from_millis(20));
    let mut reader = Reader::new(&extension, late(&|_| false), 0);
    reader.read_menu(top.0, 0);
    assert_eq!(reader.slow, ["Open with"]);

    let (top, extension) = menu(Duration::ZERO);
    let defer = |label: &str| label == "Open with";
    let mut reader = Reader::new(&extension, late(&defer), 0);
    let items = reader.read_menu(top.0, 0);
    assert_eq!(
        labels(&items),
        [
            ("Run", None, 0),
            ("Open with", Some(0), 0),
            ("Give access to", Some(1), 0)
        ]
    );
}

#[test]
fn own_commands_separators_and_repeated_commands_are_left_out() {
    let top = Menu(unsafe { CreatePopupMenu() }.unwrap());
    add(top.0, 3, "Copy");
    unsafe { AppendMenuW(top.0, MF_SEPARATOR, 0, None) }.unwrap();
    add(top.0, 4, "Scan with Defender");
    add(top.0, 4, "Scan with Defender");
    add(top.0, 6, "Ouvrir dans Oxyde");
    add(top.0, 8, "Tom && Jerry");
    add(top.0, 9, "Create shortcut");
    add(top.0, 10, "Open file location");
    add(top.0, 11, "Copy as path");
    let extension: IContextMenu2 = Extension {
        fills: Vec::new(),
        verbs: vec![
            (3, "copy"),
            (4, "scan"),
            (6, "Oxyde"),
            (9, "link"),
            (10, "opencontaining"),
            (11, "copyaspath"),
        ],
        asked: Cell::new(0),
    }
    .into();
    let extension: IContextMenu = extension.cast().unwrap();
    let items = Reader::new(&extension, Options::EAGER, 0).read_menu(top.0, 0);
    let shown: Vec<_> = items
        .iter()
        .map(|item| (item.id, item.label.as_str(), item.verb.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            (4, "Scan with Defender", Some("scan")),
            (8, "Tom & Jerry", None),
            (9, "Create shortcut", Some("link")),
            (10, "Open file location", Some("opencontaining"))
        ]
    );
}

#[test]
fn a_command_added_twice_by_its_extension_is_read_once() {
    let top = Menu(unsafe { CreatePopupMenu() }.unwrap());
    let entries = [
        (3, "Copy link"),
        (4, "Share"),
        (5, "Share"),
        (6, "Keep offline"),
        (7, "Copy link"),
        (8, "Keep offline"),
        (9, "Install"),
        (10, "Install"),
        (11, "Print"),
        (12, "Print"),
    ];
    for (id, label) in entries {
        add(top.0, id, label);
    }
    let extension: IContextMenu2 = Extension {
        fills: Vec::new(),
        verbs: vec![
            (4, "{A}"),
            (5, "Windows.ModernShare"),
            (6, "MakeAvailableOffline"),
            (7, "{B}"),
            (8, "MakeAvailableOffline"),
            (11, "print"),
        ],
        asked: Cell::new(0),
    }
    .into();
    let extension: IContextMenu = extension.cast().unwrap();
    let items = Reader::new(&extension, Options::EAGER, 0).read_menu(top.0, 0);
    let ids: Vec<_> = items.iter().map(|item| item.id).collect();
    // Two programs can name different commands alike: only a certain twin goes.
    assert_eq!(ids, [4, 5, 6, 7, 9, 10, 11, 12]);
}

#[test]
fn system_bitmap_values_are_not_read_as_bitmaps() {
    for value in [-1isize, 0, 1, 11] {
        assert!(bitmap_icon(HBITMAP(value as _)).is_none());
    }
}

#[test]
fn quick_access_pins_and_favorite_files_are_left_out() {
    let top = Menu(unsafe { CreatePopupMenu() }.unwrap());
    add(top.0, 3, "Épingler à l’accès rapide");
    add(top.0, 4, "Désépingler de l’accès rapide");
    add(top.0, 5, "Ajouter aux Favoris");
    add(top.0, 6, "Retirer des Favoris");
    add(top.0, 7, "Épingler au menu Démarrer");
    let extension: IContextMenu2 = Extension {
        fills: Vec::new(),
        verbs: vec![
            (3, "pintohome"),
            (4, "unpinfromhome"),
            (5, "pintohomefile"),
            (6, "unpinfromhomefile"),
            (7, "PinToStartScreen"),
        ],
        asked: Cell::new(0),
    }
    .into();
    let extension: IContextMenu = extension.cast().unwrap();
    let items = Reader::new(&extension, Options::EAGER, 0).read_menu(top.0, 0);
    let shown: Vec<_> = items.iter().map(|item| item.label.as_str()).collect();
    assert_eq!(shown, ["Épingler au menu Démarrer"]);
}
