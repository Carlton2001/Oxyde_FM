//! Where the time of a Windows menu goes, on this machine's extensions. One kind of item per
//! process, so that its first read is cold: `OXYDE_MENU_KIND` names it.
use super::*;
use std::path::PathBuf;

fn stages(key: &Key, flags: u32, late: bool, icons: bool) -> ([f64; 4], usize, usize) {
    let ms = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let menu = context_menu_for(&key.paths, key.background, menu_thread::owner_window()).unwrap();
    let object = ms(started);
    MENU.with(|current| *current.borrow_mut() = Some(menu.clone()));
    let started = Instant::now();
    let popup = query_menu(&menu, flags).unwrap();
    let query = ms(started);
    let started = Instant::now();
    let defer_all = |_: &str| true;
    let options = Options {
        icons,
        late: true,
        defer: if late { &defer_all } else { &defer_slow },
        ..Options::EAGER
    };
    let mut reader = Reader::new(&menu, options, 0);
    let items = reader.read_menu(popup.0, 0);
    let read = ms(started);
    let started = Instant::now();
    drop(popup);
    MENU.with(|menu| menu.borrow_mut().take());
    drop(menu);
    let verbs = items.iter().filter(|item| item.verb.is_some()).count();
    ([object, query, read, ms(started)], items.len(), verbs)
}

#[test]
#[ignore = "loads this machine's Shell extensions in a desktop session; run by hand"]
fn the_stages_of_a_read() {
    let kind = std::env::var("OXYDE_MENU_KIND").unwrap_or_else(|_| "txt".into());
    let folder = tempfile::tempdir().unwrap();
    let make = |index: usize| -> Key {
        let (path, background): (PathBuf, bool) = match kind.as_str() {
            "folder" | "background" => {
                let path = folder.path().join(format!("folder{index}"));
                std::fs::create_dir_all(&path).unwrap();
                (path, kind == "background")
            }
            extension => {
                let path = folder.path().join(format!("file{index}.{extension}"));
                std::fs::write(&path, b"Oxyde").unwrap();
                (path, false)
            }
        };
        Key {
            paths: vec![path.to_str().unwrap().to_owned()],
            background,
        }
    };
    let show = |name: &str, (stages, items, verbs): ([f64; 4], usize, usize)| {
        eprintln!(
            "{kind:>10} {name:<22} object {:6.1} query {:6.1} read {:6.1} drop {:5.1} = {:6.1} ms; {items} entries, {verbs} with a verb",
            stages[0], stages[1], stages[2], stages[3], stages.iter().sum::<f64>()
        );
    };
    let run = |key: Key, flags: u32, late: bool, icons: bool| {
        menu_thread::call(move || stages(&key, flags, late, icons)).unwrap()
    };
    show("cold", run(make(0), FLAGS, false, true));
    let median = |name: &str, flags: u32, late: bool, icons: bool, from: usize| {
        let mut rounds: Vec<_> = (0..9)
            .map(|round| run(make(from + round), flags, late, icons))
            .collect();
        rounds.sort_by(|a, b| a.0.iter().sum::<f64>().total_cmp(&b.0.iter().sum::<f64>()));
        show(name, rounds[rounds.len() / 2]);
    };
    median("warm, as now", FLAGS, false, true, 1);
    median("submenus later", FLAGS, true, true, 20);
    median("submenus later, no icon", FLAGS, true, false, 40);
}

fn sample(folder: &std::path::Path, kind: &str, index: usize) -> Key {
    let background = kind == "background";
    let path = if background || kind == "folder" {
        let path = folder.join(format!("{kind}{index}"));
        std::fs::create_dir_all(&path).unwrap();
        path
    } else {
        let path = folder.join(format!("file{index}.{kind}"));
        std::fs::write(&path, b"Oxyde").unwrap();
        path
    };
    Key {
        paths: vec![path.to_str().unwrap().to_owned()],
        background,
    }
}

#[test]
#[ignore = "loads this machine's Shell extensions in a desktop session; run by hand"]
fn the_query_flags() {
    use windows::Win32::UI::Shell::*;
    let kind = std::env::var("OXYDE_MENU_KIND").unwrap_or_else(|_| "txt".into());
    let folder = tempfile::tempdir().unwrap();
    let variants: [(&str, u32); 9] = [
        ("as now", FLAGS),
        ("normal only", CMF_NORMAL),
        ("async verb state", FLAGS | CMF_ASYNCVERBSTATE),
        ("optimize for invoke", FLAGS | CMF_OPTIMIZEFORINVOKE),
        ("no default pick", FLAGS | CMF_DONOTPICKDEFAULT),
        ("item menu", FLAGS | CMF_ITEMMENU),
        ("no static verbs", FLAGS | CMF_NOVERBS),
        ("verbs only", FLAGS | CMF_VERBSONLY),
        ("sync cascades", FLAGS | CMF_SYNCCASCADEMENU),
    ];
    let mut times = vec![Vec::new(); variants.len()];
    let mut counts = vec![0; variants.len()];
    for round in 0..8 {
        for (index, (_, flags)) in variants.iter().enumerate() {
            let key = sample(folder.path(), &kind, round * 100 + index);
            let flags = *flags;
            let (stages, items, _) =
                menu_thread::call(move || stages(&key, flags, true, true)).unwrap();
            if round > 0 {
                times[index].push(stages.iter().sum::<f64>());
            }
            counts[index] = items;
        }
    }
    for (index, (name, _)) in variants.iter().enumerate() {
        times[index].sort_by(f64::total_cmp);
        let median = times[index][times[index].len() / 2];
        eprintln!(
            "{kind:>10} {name:<20} {median:6.1} ms, {} entries",
            counts[index]
        );
    }
}

#[test]
#[ignore = "loads this machine's Shell extensions in a desktop session; run by hand"]
fn a_warm_up_spares_the_first_reads() {
    let folder = tempfile::tempdir().unwrap();
    let run = |kind: &str, index: usize| {
        let key = sample(folder.path(), kind, index);
        let started = Instant::now();
        menu_thread::call(move || stages(&key, FLAGS, true, true)).unwrap();
        eprintln!(
            "  {kind:>10} {:6.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    };
    let memory = || {
        use windows::Win32::System::ProcessStatus::*;
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        unsafe {
            let process = windows::Win32::System::Threading::GetCurrentProcess();
            let _ = GetProcessMemoryInfo(process, &mut counters, size_of_val(&counters) as u32);
        }
        counters.PagefileUsage as f64 / 1e6
    };
    let before = memory();
    eprintln!("warm-up:");
    let started = Instant::now();
    for kind in ["folder", "background", "txt"] {
        run(kind, 0);
    }
    eprintln!(
        "  total {:.0} ms, {:.1} MB more",
        started.elapsed().as_secs_f64() * 1000.0,
        memory() - before
    );
    eprintln!("first of each kind after it:");
    for kind in [
        "folder",
        "background",
        "txt",
        "zip",
        "jpg",
        "exe",
        "mp4",
        "pdf",
    ] {
        run(kind, 1);
    }
}

/// Every entry Windows gives, those Oxyde leaves out included.
fn raw_entries(paths: &[String], background: bool) -> Vec<(String, Option<String>)> {
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuStringW, MF_BYPOSITION};
    let menu = context_menu_for(paths, background, menu_thread::owner_window()).unwrap();
    let popup = query_menu(&menu, FLAGS).unwrap();
    let count = crate::platform::windows_shell::menu_read::item_count(popup.0);
    (0..count.max(0))
        .filter_map(|position| {
            let mut text = [0u16; 256];
            let length =
                unsafe { GetMenuStringW(popup.0, position as u32, Some(&mut text), MF_BYPOSITION) }
                    as usize;
            let mut info = windows::Win32::UI::WindowsAndMessaging::MENUITEMINFOW {
                cbSize: size_of::<windows::Win32::UI::WindowsAndMessaging::MENUITEMINFOW>() as u32,
                fMask: windows::Win32::UI::WindowsAndMessaging::MIIM_ID,
                ..Default::default()
            };
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetMenuItemInfoW(
                    popup.0,
                    position as u32,
                    true,
                    &mut info,
                )
            }
            .ok()?;
            (length > 0).then(|| {
                (
                    String::from_utf16_lossy(&text[..length]),
                    crate::platform::windows_shell::canonical_verb(&menu, info.wID),
                )
            })
        })
        .collect()
}

#[test]
#[ignore = "loads this machine's Shell extensions in a desktop session; run by hand"]
fn the_verbs_of_each_kind() {
    let folder = tempfile::tempdir().unwrap();
    let list = |name: &str, paths: Vec<String>, background: bool| {
        let mut kept = read(&paths, background).unwrap().items;
        let raw = {
            let paths = paths.clone();
            menu_thread::call(move || raw_entries(&paths, background)).unwrap()
        };
        eprintln!("{name}:");
        for (label, verb) in raw {
            let clean = crate::platform::windows_shell::new_menu::clean_label(&label);
            let place = kept
                .iter()
                .position(|item| item.label == clean && item.verb == verb);
            let shown = place.map(|place| kept.remove(place)).is_some();
            eprintln!("  {} {clean:<46} {verb:?}", if shown { " " } else { "-" });
        }
    };
    let kinds = std::env::var("OXYDE_MENU_KIND").unwrap_or_else(|_| "txt".into());
    for kind in kinds.split(',') {
        if let Some(place) = kind.strip_prefix('@') {
            list(kind, vec![place.to_owned()], false);
            list(&format!("{kind} background"), vec![place.to_owned()], true);
            continue;
        }
        if let Some(kind) = kind.strip_prefix("2") {
            let paths = (0..2).flat_map(|index| sample(folder.path(), kind, 50 + index).paths);
            list(&format!("2 {kind}"), paths.collect(), false);
            continue;
        }
        let key = sample(folder.path(), kind, 0);
        list(kind, key.paths, key.background);
    }
}
