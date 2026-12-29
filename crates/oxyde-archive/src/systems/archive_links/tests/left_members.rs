use super::*;

fn left(names: &[&str]) -> LeftMembers {
    let named = |name: &&str| (name.to_string(), MemberLeft::NotCopied);
    LeftMembers::new(names.iter().map(named).collect())
}

#[test]
fn members_left_are_told_for_what_was_selected_only() {
    let left = left(&[
        "docs/z",
        "docs-old/x",
        "docs/a/l",
        "docs",
        "top",
        "docs.txt",
    ]);
    let below = |path: &str| -> Vec<String> {
        let found = left.named_from_folder_of(Path::new(path));
        found.into_iter().map(|(name, _)| name).collect()
    };
    assert_eq!(below("docs"), ["docs/z", "docs/a/l", "docs"]);
    assert_eq!(below("docs/a"), ["a/l"]);
    assert_eq!(below("docs/a/l"), ["l"]);
    assert_eq!(below("doc"), [""; 0]);
    assert_eq!(below("").len(), 6);
    for (path, held) in [
        ("docs/z", true),
        ("docs/a", false),
        ("top", true),
        ("t", false),
    ] {
        assert_eq!(left.holds(Path::new(path)), held, "{path}");
    }
}

/// Compared each with each, these would take several minutes.
#[test]
fn a_large_selection_of_links_is_told_at_once() {
    let names: Vec<String> = (0..100_000)
        .map(|index| format!("links/l{index}"))
        .collect();
    let left = left(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let started = std::time::Instant::now();
    for name in &names {
        assert!(left.holds(Path::new(name)));
        assert_eq!(left.named_from_folder_of(Path::new(name)).len(), 1);
    }
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}
