use super::*;
use std::path::Path;

fn results(receiver: std::sync::mpsc::Receiver<QuickSearchEvent>) -> Vec<FileEntry> {
    let mut files = Vec::new();
    loop {
        match receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("search completion")
        {
            QuickSearchEvent::Batch(batch) => files.extend(batch),
            QuickSearchEvent::ArchiveSearched { .. } => {}
            QuickSearchEvent::Finished { limited } => {
                assert!(!limited);
                return files;
            }
            QuickSearchEvent::Failed(error)
            | QuickSearchEvent::ContentSkipped { detail: error, .. } => panic!("{error}"),
            QuickSearchEvent::ArchiveSkipped { .. } => panic!("unexpected archive warning"),
        }
    }
}

fn search(root: &Path, advanced: bool, show_hidden: bool, show_system: bool) -> Vec<FileEntry> {
    let root = root.to_string_lossy().into_owned();
    let token = Arc::new(AtomicBool::new(false));
    results(if advanced {
        advanced_search(
            root,
            AdvancedSearchOptions {
                query: "needle".into(),
                recursive: true,
                ..Default::default()
            },
            100,
            show_hidden,
            show_system,
            token,
        )
    } else {
        quick_search(root, "needle".into(), 100, show_hidden, show_system, token)
    })
}

#[test]
fn user_directories_with_system_names_are_searchable() {
    let temp = tempfile::tempdir().unwrap();
    for name in [
        "Windows",
        "ProgramData",
        "$Recycle.Bin",
        "System Volume Information",
        "WinSxS",
    ] {
        let dir = temp.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("needle.txt"), b"fixture").unwrap();
    }
    for advanced in [false, true] {
        assert_eq!(search(temp.path(), advanced, false, false).len(), 5);
    }
}

#[cfg(target_os = "windows")]
fn set_attributes(path: &Path, attributes: u32) {
    oxyde_platform_windows::platform::platform()
        .set_fixture_file_attributes(path, attributes)
        .unwrap();
}

#[cfg(target_os = "windows")]
#[test]
fn listing_quick_and_advanced_share_attribute_precedence_and_traversal() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let temp = tempfile::tempdir().unwrap();
    for (name, attrs) in [("plain", 0x80), ("hidden", 2), ("system", 4), ("both", 6)] {
        let file = temp.path().join(format!("needle_{name}.txt"));
        std::fs::write(&file, b"fixture").unwrap();
        set_attributes(&file, attrs);
        let dir = temp.path().join(format!("{name}_branch"));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("needle_child.txt"), b"fixture").unwrap();
        set_attributes(&dir, attrs);
    }
    for (hidden, system, expected) in [
        (false, false, 1),
        (true, false, 2),
        (false, true, 3),
        (true, true, 4),
    ] {
        let listing = runtime
            .block_on(crate::commands::io::list_dir(
                temp.path().to_string_lossy().into_owned(),
                Some(hidden),
                Some(system),
            ))
            .unwrap();
        let listed: std::collections::BTreeSet<_> = listing
            .iter()
            .filter(|f| !f.is_dir)
            .map(|f| f.path.clone())
            .collect();
        assert_eq!(listed.len(), expected);
        for advanced in [false, true] {
            let files = search(temp.path(), advanced, hidden, system);
            let direct: std::collections::BTreeSet<_> = files
                .iter()
                .filter(|f| Path::new(&f.path).parent() == Some(temp.path()))
                .map(|f| f.path.clone())
                .collect();
            assert_eq!(
                direct, listed,
                "advanced={advanced}, hidden={hidden}, system={system}"
            );
            assert_eq!(
                files.len(),
                expected * 2,
                "branch pruning must use attributes too"
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn names_alone_hide_the_same_files_as_a_listing() {
    let temp = tempfile::tempdir().unwrap();
    for name in ["needle", ".needle", "needle~", "needle_listed", "other"] {
        std::fs::write(temp.path().join(name), b"fixture").unwrap();
    }
    std::fs::write(temp.path().join(".hidden"), "needle_listed\n").unwrap();
    for advanced in [false, true] {
        let shown = search(temp.path(), advanced, false, false);
        assert_eq!(shown.len(), 1, "advanced={advanced}");
        assert_eq!(shown[0].name, "needle");
        assert_eq!(shown[0].size, 7);
        let all = search(temp.path(), advanced, true, false);
        assert_eq!(all.len(), 4, "advanced={advanced}");
        assert_eq!(all.iter().filter(|file| file.is_hidden).count(), 3);
    }
}

/// The names of the entries under `root` whose metadata was read since the last call.
#[cfg(target_os = "linux")]
fn metadata_reads(root: &Path) -> std::collections::BTreeSet<String> {
    let mut reads = METADATA_READS.lock().unwrap();
    let (own, others) = std::mem::take(&mut *reads)
        .into_iter()
        .partition(|path| path.starts_with(root));
    *reads = others;
    let own: Vec<PathBuf> = own;
    own.iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[cfg(target_os = "linux")]
#[test]
fn only_the_files_whose_name_matches_have_their_metadata_read() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("folder")).unwrap();
    for name in ["needle", ".needle", "needle~", "other", "folder/another"] {
        std::fs::write(temp.path().join(name), b"fixture").unwrap();
    }
    for advanced in [false, true] {
        // A folder is always read, to be entered or not.
        assert_eq!(search(temp.path(), advanced, false, false).len(), 1);
        let reads = metadata_reads(temp.path());
        let reads: Vec<_> = reads.iter().map(String::as_str).collect();
        assert_eq!(reads, ["folder", "needle"], "advanced={advanced}");
        assert_eq!(search(temp.path(), advanced, true, false).len(), 3);
        let reads = metadata_reads(temp.path());
        let reads: Vec<_> = reads.iter().map(String::as_str).collect();
        assert_eq!(
            reads,
            [".needle", "folder", "needle", "needle~"],
            "advanced={advanced}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn entries_with_unreadable_metadata_are_not_results() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("needle_readable"), b"fixture").unwrap();
    let folder = temp.path().join("listed_only");
    std::fs::create_dir_all(folder.join("needle_folder")).unwrap();
    std::fs::write(folder.join("needle_file"), b"fixture").unwrap();
    std::fs::write(folder.join("needle_folder/needle_child"), b"fixture").unwrap();
    // Names can be listed, but nothing inside can be examined.
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o444)).unwrap();
    let examined = std::fs::symlink_metadata(folder.join("needle_file")).is_ok();
    let names: Vec<Vec<String>> = [false, true]
        .into_iter()
        .map(|advanced| {
            let files = search(temp.path(), advanced, true, true);
            files.into_iter().map(|file| file.name).collect()
        })
        .collect();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!examined, "run this test as an ordinary user, not root");
    assert_eq!(names, [["needle_readable"], ["needle_readable"]]);
}
