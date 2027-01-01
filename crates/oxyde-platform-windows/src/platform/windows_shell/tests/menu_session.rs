use super::*;

fn command(id: i32, label: &str, verb: Option<&str>) -> WinMenuItem {
    WinMenuItem {
        id,
        label: label.into(),
        verb: verb.map(str::to_owned),
        ..Default::default()
    }
}

fn submenu(label: &str, children: Vec<WinMenuItem>, lazy: Option<u32>) -> WinMenuItem {
    WinMenuItem {
        id: -1,
        label: label.into(),
        has_submenu: true,
        children,
        lazy,
        ..Default::default()
    }
}

#[test]
fn a_command_read_again_is_found_only_when_unique() {
    let items = vec![
        command(4, "Scan", Some("scan")),
        submenu(
            "Send to",
            vec![command(9, "Desktop", None), command(10, "Mail", None)],
            None,
        ),
        command(11, "Mail", None),
    ];
    assert_eq!(
        matching_command(&items, &command(1, "Desktop", None)),
        Some(9)
    );
    assert_eq!(
        matching_command(&items, &command(1, "Scan", Some("scan"))),
        Some(4)
    );
    assert_eq!(matching_command(&items, &command(1, "Scan", None)), None);
    assert_eq!(matching_command(&items, &command(1, "Mail", None)), None);
}

#[test]
fn commands_run_in_the_folder_of_the_items_or_of_the_empty_space() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    let wide = |path: &std::path::Path| -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    };
    let key = |path: &std::path::Path, background| Key {
        paths: vec![path.to_str().unwrap().to_owned()],
        background,
    };
    assert_eq!(directory(&key(&file, false)), wide(folder.path()));
    assert_eq!(directory(&key(folder.path(), true)), wide(folder.path()));
}

/// A menu whose submenus came late: Send to filled since, Give access to filled empty, Open
/// with not filled yet.
fn stub_session() -> Session {
    let menu: IContextMenu = {
        #[windows::core::implement(IContextMenu)]
        struct Menu;
        impl windows::Win32::UI::Shell::IContextMenu_Impl for Menu_Impl {
            fn QueryContextMenu(
                &self,
                _: windows::Win32::UI::WindowsAndMessaging::HMENU,
                _: u32,
                _: u32,
                _: u32,
                _: u32,
            ) -> windows::core::HRESULT {
                windows::core::HRESULT(0)
            }
            fn InvokeCommand(&self, _: *const CMINVOKECOMMANDINFO) -> windows::core::Result<()> {
                Ok(())
            }
            fn GetCommandString(
                &self,
                _: usize,
                _: u32,
                _: *const u32,
                _: windows::core::PSTR,
                _: u32,
            ) -> windows::core::Result<()> {
                Err(windows::Win32::Foundation::E_NOTIMPL.into())
            }
        }
        Menu.into()
    };
    let popup = query_menu(&menu, 0).unwrap();
    let at = Lazy {
        menu: popup.0,
        position: 0,
        depth: 1,
    };
    let filled = |items: Option<Vec<WinMenuItem>>| LateSubmenu {
        at,
        items,
        tried: true,
    };
    let now = Instant::now();
    Session {
        id: 7,
        key: Key {
            paths: Vec::new(),
            background: false,
        },
        _popup: popup,
        menu,
        directory: vec![0],
        items: vec![
            submenu("Send to", Vec::new(), Some(0)),
            submenu("Give access to", Vec::new(), Some(1)),
            submenu("Open with", Vec::new(), Some(2)),
        ],
        late: vec![
            filled(Some(vec![command(9, "Desktop", None)])),
            filled(Some(Vec::new())),
            filled(None),
        ],
        read_at: now,
        used_at: now,
        closed_at: None,
    }
}

#[test]
fn a_snapshot_shows_the_late_submenus_filled_since() {
    let session = stub_session();
    let snapshot = session.snapshot();
    assert_eq!(snapshot.session, 7);
    let shown: Vec<_> = snapshot
        .items
        .iter()
        .map(|item| (item.label.as_str(), item.lazy, item.children.len()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Send to", None, 1),
            ("Give access to", Some(1), 0),
            ("Open with", Some(2), 0)
        ]
    );
    assert_eq!(session.items[0].lazy, Some(0));
}

#[test]
fn a_menu_goes_shortly_after_its_menus_close_and_fills_nothing_meanwhile() {
    let held = || SESSION.with(|session| session.borrow().is_some());
    let mut session = stub_session();
    session.late[2].tried = false;
    session.closed_at = Some(Instant::now());
    SESSION.with(|current| *current.borrow_mut() = Some(session));
    let menu_thread::Idle::Wait(Some(left)) = idle() else {
        panic!("a closed menu is filled or let go at once");
    };
    assert!(left <= CLOSED_FOR && held());

    SESSION.with(|current| {
        let mut current = current.borrow_mut();
        let session = current.as_mut().unwrap();
        session.closed_at = Some(Instant::now() - CLOSED_FOR);
    });
    assert!(matches!(idle(), menu_thread::Idle::Wait(None)));
    assert!(!held());

    let mut session = stub_session();
    session.used_at = Instant::now() - KEEP_FOR;
    SESSION.with(|current| *current.borrow_mut() = Some(session));
    idle();
    assert!(!held());
}

/// Times a menu read cold, then one prefetched, on this machine's extensions.
#[test]
#[ignore = "loads this machine's Shell extensions in a desktop session; run by hand"]
fn a_prefetched_menu_answers_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let files: Vec<String> = ["cold.txt", "warm.txt", "late.txt"]
        .iter()
        .map(|name| {
            let file = folder.path().join(name);
            std::fs::write(&file, b"Oxyde").unwrap();
            file.to_str().unwrap().to_owned()
        })
        .collect();
    let timed = |paths: &[String]| {
        let started = Instant::now();
        let menu = read(paths, false).unwrap();
        (menu, started.elapsed())
    };
    let (cold, cold_took) = timed(&files[..1]);
    let (_, again_took) = timed(&files[1..2]);
    prefetch(&files[2..], false, false);
    std::thread::sleep(Duration::from_secs(2));
    let (warm, warm_took) = timed(&files[2..]);
    eprintln!(
        "cold {cold_took:?}, again {again_took:?}, prefetched {warm_took:?}; {} entries, {} with \
         icons, late submenus {:?}",
        warm.items.len(),
        warm.items.iter().filter(|item| item.icon.is_some()).count(),
        warm.items
            .iter()
            .filter(|item| item.lazy.is_some())
            .map(|item| &item.label)
            .collect::<Vec<_>>()
    );
    for item in &warm.items {
        eprintln!(
            "  {:?} id {} verb {:?} icon {:?} children {} lazy {:?}",
            item.label,
            item.id,
            item.verb,
            item.icon,
            item.children.len(),
            item.lazy
        );
    }
    assert!(!cold.items.is_empty());
    assert!(warm_took < Duration::from_millis(50), "{warm_took:?}");
    for item in warm.items.iter().filter(|item| item.lazy.is_some()) {
        let children = submenu_items(warm.session, item.lazy.unwrap());
        eprintln!("{}: {:?}", item.label, children.map(|items| items.len()));
    }
}

fn submenu_items(session: u64, lazy: u32) -> Result<Vec<WinMenuItem>, CommandError> {
    super::submenu(session, lazy)
}

#[test]
fn a_prefetch_keeps_the_menu_whose_number_the_pinned_rows_bear() {
    let mut session = stub_session();
    session.read_at = Instant::now() - Duration::from_secs(10);
    session.closed_at = Some(Instant::now());
    let key = session.key.clone();
    SESSION.with(|current| *current.borrow_mut() = Some(session));
    assert_eq!(read_here(key, PREFETCH_AGAIN_AFTER).unwrap().session, 7);
    let closed = SESSION.with(|current| current.borrow().as_ref().unwrap().closed_at);
    assert!(closed.is_none());
    const { assert!(PREFETCH_AGAIN_AFTER.as_secs() > REUSE_FOR.as_secs()) };
}
