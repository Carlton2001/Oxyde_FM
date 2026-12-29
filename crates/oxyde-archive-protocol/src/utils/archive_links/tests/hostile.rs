use super::*;
use std::collections::VecDeque;

fn link(target: &str) -> Node {
    Node::Link(Some(target.into()))
}
fn confined(member: &str, target: &str) -> Option<String> {
    confined_target(Path::new(member), target)
}

#[test]
fn a_target_that_could_leave_the_folder_is_refused() {
    let long = "a".repeat(MAX_TARGET + 1);
    for target in [
        "/etc/passwd",
        "\\Windows",
        "\\\\server\\share",
        "//server/share",
        "\\\\?\\C:\\Windows",
        "\\??\\C:\\Windows",
        "C:",
        "C:\\Windows",
        "c:/Windows",
        "..",
        "../x",
        "../../x",
        "sub/..",
        "x/../../y",
        "./x/../y",
        "x\\..\\..\\y",
        "a\0b",
        "a\nb",
        "",
        &long,
    ] {
        assert_eq!(confined("link", target), None, "{target:?}");
    }
    assert_eq!(confined("a/link", "../../x"), None);
    assert_eq!(confined("a/link", "..\\..\\x"), None);
}

#[test]
fn a_target_that_stays_inside_is_kept() {
    for (member, target, kept) in [
        ("link", "file", "file"),
        ("link", ".", "."),
        ("link", "./a/b", "./a/b"),
        ("a/link", "..", ".."),
        ("a/link", "../b/", "../b/"),
        ("a/b/link", "../../c", "../../c"),
        ("link", "a..b/...c", "a..b/...c"),
    ] {
        assert_eq!(confined(member, target).as_deref(), Some(kept), "{target}");
    }
    // Between names on Windows only: created as it is elsewhere.
    for (member, target, windows) in [("link", "a\\b", "a/b"), ("a/link", "..\\b\\c", "../b/c")] {
        let kept = if cfg!(windows) { windows } else { target };
        assert_eq!(confined(member, target).as_deref(), Some(kept), "{target}");
    }
    // An ordinary name elsewhere.
    for target in ["NUL", "x:stream", "end.", "a?"] {
        assert_eq!(
            confined("link", target).is_none(),
            cfg!(windows),
            "{target}"
        );
    }
}

/// What the disk does with a link: `..` leaves the folder reached, not the name written.
fn walk(
    disk: &HashMap<String, Option<String>>,
    start: &str,
    separators: &'static [char],
) -> Option<String> {
    let mut left: VecDeque<String> = parts(start, separators).map(str::to_owned).collect();
    let mut found: Vec<String> = Vec::new();
    let mut hops = 0;
    while let Some(part) = left.pop_front() {
        if part == ".." {
            // Above the extraction folder: what must never happen.
            found.pop().expect("left the extraction folder");
            continue;
        }
        found.push(part);
        match disk.get(&found.join("/"))? {
            None => {}
            Some(target) => {
                hops += 1;
                if hops > 40 {
                    return None;
                }
                found.pop();
                parts(target, separators)
                    .rev()
                    .for_each(|part| left.push_front(part.into()));
            }
        }
    }
    Some(found.join("/"))
}

/// Every tree of three links in nested folders, with every target the rule accepts among
/// these: none leads out, however they chain, and whether `\` separates names or not.
#[test]
fn accepted_links_never_lead_out_together() {
    let steps = ["..", "a", "b", "l", "m"];
    let mut targets = Vec::new();
    for one in steps {
        targets.push(one.to_string());
        for two in steps {
            targets.push(format!("{one}/{two}"));
            if one == ".." || two == ".." {
                targets.push(format!("{one}\\{two}"));
            }
            for three in ["..", "l", "m"] {
                targets.push(format!("{one}/{two}/{three}"));
                if one == ".." {
                    targets.push(format!("..\\{two}/{three}"));
                    targets.push(format!("../{two}\\{three}"));
                }
            }
        }
    }
    let places = ["l", "a/m", "a/b/n"];
    let mut disk: HashMap<String, Option<String>> = ["a", "b", "c", "a/b", "a/b/c"]
        .into_iter()
        .map(|folder| (folder.into(), None))
        .collect();
    let accepted = |place| targets.iter().filter(move |t| confined(place, t).is_some());
    let mut trees = 0;
    for first in accepted(places[0]) {
        disk.insert(places[0].into(), Some(first.clone()));
        for second in accepted(places[1]) {
            disk.insert(places[1].into(), Some(second.clone()));
            for third in accepted(places[2]) {
                disk.insert(places[2].into(), Some(third.clone()));
                trees += 1;
                for place in places {
                    for separators in [HERE, EITHER] {
                        walk(&disk, place, separators);
                    }
                }
            }
        }
    }
    assert!(trees > 10_000, "{trees}");
}

fn tree(members: &[(&str, Node)]) -> Tree {
    Tree::new(members.iter().map(|(path, node)| (*path, node.clone())))
}

#[test]
fn links_are_resolved_inside_the_archive_only() {
    let mut tree = tree(&[
        ("docs/guide/one.txt", Node::File(3)),
        ("docs/current", link("guide")),
        ("docs/current-one", link("current/../guide/one.txt")),
        ("latest", link("docs/current/")),
        ("up", link("docs/..")),
        ("hard", Node::HardLink("./docs/guide/one.txt".into())),
        ("hard-link", Node::HardLink("latest".into())),
        ("out", link("../x")),
        ("out-late", link("docs/current/../../../x")),
        ("root", link("/docs")),
        ("gone", link("nothing")),
        ("through-file", link("docs/guide/one.txt/x")),
        ("loop", link("loop")),
        ("ping", link("pong")),
        ("pong", link("ping/x")),
        ("unread", Node::Link(None)),
        ("device", Node::Other),
    ]);
    let folder = |path: &str| Resolved::Folder(path.into());
    let file = |path: &str| Resolved::File(path.into());
    for (path, expected) in [
        ("latest", folder("docs/guide")),
        ("latest/one.txt", file("docs/guide/one.txt")),
        ("docs/current-one", file("docs/guide/one.txt")),
        ("up", folder("")),
        ("up/up/docs", folder("docs")),
        ("hard", file("docs/guide/one.txt")),
        ("hard-link/one.txt", file("docs/guide/one.txt")),
        ("unread/x", Resolved::Unread("unread".into())),
    ] {
        assert_eq!(tree.resolve(path), expected, "{path}");
    }
    for path in [
        "out",
        "out-late",
        "root",
        "gone",
        "through-file",
        "loop",
        "ping",
        "device",
        "..",
        "docs/../..",
    ] {
        assert_eq!(tree.resolve(path), Resolved::Nowhere, "{path}");
    }
    tree.learn("unread", Node::Link(Some("docs".into())));
    assert_eq!(tree.resolve("unread"), folder("docs"));
    tree.learn("unread", Node::Other);
    assert_eq!(tree.resolve("unread"), Resolved::Nowhere);
}

#[test]
fn a_folder_with_members_wins_over_a_link_of_its_name_in_both_orders() {
    for members in [
        [("a", link("/etc")), ("a/passwd", Node::File(1))],
        [("a/passwd", Node::File(1)), ("a", link("/etc"))],
    ] {
        let tree = tree(&members);
        assert!(tree.is_folder("a"));
        assert_eq!(tree.resolve("a"), Resolved::Folder("a".into()));
        let archive = Path::new("x.tar");
        let mut entries: Vec<FileEntry> = members
            .iter()
            .map(|(path, node)| FileEntry {
                path: archive.join(path).to_string_lossy().into_owned(),
                archive_member: matches!(node, Node::Link(_))
                    .then(|| Box::new(ArchiveMember::SymbolicLink(Some("/etc".into())))),
                ..FileEntry::default()
            })
            .collect();
        settle(archive, &mut entries);
        let a = entries.iter().find(|e| !e.path.contains("passwd")).unwrap();
        assert!(a.is_dir && !a.is_symlink && a.archive_member.is_none());
    }
}

#[test]
fn circles_of_long_targets_stay_bounded() {
    let long = "../x/".repeat(700) + "next";
    let members: Vec<(String, Node)> = (0..20_000)
        .map(|index| (format!("x/l{index}"), link(&long)))
        .chain([("x/next".into(), link("l1"))])
        .collect();
    let started = std::time::Instant::now();
    let tree = Tree::new(
        members
            .iter()
            .map(|(path, node)| (path.as_str(), node.clone())),
    );
    for (path, _) in &members {
        tree.resolve(path);
    }
    assert_eq!(tree.steps.get(), 0);
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}

/// A path of 32 KB costs no more at each step than its last name.
#[test]
fn links_in_a_deep_folder_stay_bounded() {
    let deep = vec!["d".repeat(500); 63].join("/");
    let circle = "x/../".repeat(800) + "next";
    let members: Vec<(String, Node)> = [(format!("{deep}/x/y"), Node::File(1))]
        .into_iter()
        .chain((0..500).map(|index| (format!("{deep}/l{index}"), link(&circle))))
        .chain([(format!("{deep}/next"), link("l1"))])
        .chain((0..500).map(|index| {
            let target = format!("{deep}/h{}", index + 1);
            (format!("{deep}/h{index}"), Node::HardLink(target.into()))
        }))
        .collect();
    let started = std::time::Instant::now();
    let members = members.iter();
    let mut entries: Vec<FileEntry> = members
        .map(|(path, node)| FileEntry {
            path: Path::new("x.tar").join(path).to_string_lossy().into_owned(),
            archive_member: match node.clone() {
                Node::Link(target) => Some(Box::new(ArchiveMember::SymbolicLink(target))),
                Node::HardLink(target) => Some(Box::new(ArchiveMember::HardLink(target))),
                _ => None,
            },
            ..FileEntry::default()
        })
        .collect();
    settle(Path::new("x.tar"), &mut entries);
    println!("settled in {:?}", started.elapsed());
    assert!(entries[1..].iter().all(|entry| entry.is_broken_link));
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// The data Windows records: `mklink l f`, then `mklink /J`, as 7-Zip keeps them.
#[test]
fn windows_links_give_the_name_they_show() {
    let data = |tag: u32, flags: Option<u32>, real: &str, shown: &str| {
        let wide =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let (real, shown) = (wide(real), wide(shown));
        let mut data = tag.to_le_bytes().to_vec();
        data.extend([0; 4]);
        for value in [shown.len(), real.len(), 0, shown.len()] {
            data.extend((value as u16).to_le_bytes());
        }
        data.extend(flags.iter().flat_map(|flags| flags.to_le_bytes()));
        data.extend(shown);
        data.extend(real);
        data
    };
    let here = |text: &str| Some(from_windows(text.to_owned()));
    let relative = data(0xA000_000C, Some(1), "..\\f", "..\\f");
    assert_eq!(reparse_text(&relative).as_deref(), Some("..\\f"));
    assert_eq!(reparse_target(&relative), here("..\\f"));
    assert_eq!(
        confined("a/link", &reparse_target(&relative).unwrap()).as_deref(),
        Some("../f")
    );
    let junction = data(0xA000_0003, None, "\\??\\C:\\x", "C:\\x");
    assert_eq!(reparse_target(&junction), here("C:\\x"));
    let unnamed = data(0xA000_0003, None, "\\??\\C:\\x", "");
    let target = reparse_target(&unnamed).unwrap();
    assert_eq!(confined("link", &target), None);
    assert_eq!(Some(target), here("\\??\\C:\\x"));
    let mut wsl = 0xA000_001Du32.to_le_bytes().to_vec();
    wsl.extend([0; 8]);
    wsl.extend(b"../f");
    assert_eq!(reparse_target(&wsl).as_deref(), Some("../f"));
    for end in 0..relative.len() - 8 {
        assert_eq!(reparse_target(&relative[..end]), None, "{end}");
    }
    assert_eq!(reparse_target(&[0xff; 64]), None);
}
