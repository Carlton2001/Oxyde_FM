use super::*;

fn check_conflicts_real(
    paths: Vec<String>,
    target: String,
) -> Result<Vec<ConflictEntry>, CommandError> {
    super::check_conflicts_real(paths, target, true, &|| Ok(()))
}

#[test]
fn conflict_preparation_rechecks_changed_targets_and_keeps_file_directory_totals() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source/selected");
    let target_parent = root.path().join("target");
    let target = target_parent.join("selected");
    for directory in [&source, &target] {
        std::fs::create_dir_all(directory.join("d")).unwrap();
    }
    std::fs::write(source.join("x"), [42; 3]).unwrap();
    std::fs::write(source.join("d/y"), [42; 7]).unwrap();
    std::fs::write(target.join("x"), [42; 5]).unwrap();
    std::fs::write(target.join("d/y"), [42; 11]).unwrap();
    let check = || {
        check_conflicts_real(
            vec![source.to_string_lossy().into_owned()],
            target_parent.to_string_lossy().into_owned(),
        )
        .unwrap()
    };
    let first = check();
    assert_eq!(first.len(), 4);
    // Checked again without the totals, the same items are in conflict.
    let again = super::check_conflicts_real(
        vec![source.to_string_lossy().into_owned()],
        target_parent.to_string_lossy().into_owned(),
        false,
        &|| Ok(()),
    );
    let again = again.unwrap();
    let pairs = |conflicts: &[ConflictEntry]| {
        let pairs = conflicts.iter();
        let mut pairs: Vec<_> = pairs
            .map(|it| (it.source.path.clone(), it.target.path.clone()))
            .collect();
        pairs.sort();
        pairs
    };
    assert_eq!(pairs(&again), pairs(&first));
    assert!(again.iter().all(|it| it.source.folders_count.is_none()));
    assert_eq!(
        (
            first[0].source.size,
            first[0].source.folders_count,
            first[0].source.files_count
        ),
        (10, Some(1), Some(2))
    );
    assert_eq!(first[0].target.size, 16);
    std::fs::write(target.join("d/y"), [42; 22]).unwrap();
    assert_eq!(check()[0].target.size, 27);
    assert!(target
        .canonicalize()
        .unwrap()
        .starts_with(root.path().canonicalize().unwrap()));
    std::fs::remove_dir_all(&target).unwrap();
    std::fs::write(&target, [42; 9]).unwrap();
    let replacement = check();
    assert_eq!(replacement.len(), 1);
    assert_eq!(replacement[0].target.size, 9);
    assert_eq!(replacement[0].target.files_count, Some(1));
}

#[cfg(not(target_os = "windows"))]
#[test]
fn links_conflict_as_single_items_including_broken_targets() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    let source = root.path().join("source");
    let target = root.path().join("target");
    for directory in [&outside, &source, &target.join("folder")] {
        std::fs::create_dir_all(directory).unwrap();
    }
    std::fs::write(outside.join("child"), b"outside").unwrap();
    std::fs::write(target.join("folder/child"), b"target").unwrap();
    std::os::unix::fs::symlink(&outside, source.join("folder")).unwrap();
    std::os::unix::fs::symlink("missing", target.join("broken")).unwrap();
    std::fs::write(source.join("broken"), b"source").unwrap();
    let conflicts = check_conflicts_real(
        ["folder", "broken"]
            .map(|name| source.join(name).to_string_lossy().into_owned())
            .into(),
        target.to_string_lossy().into_owned(),
    )
    .unwrap();
    let names: Vec<_> = conflicts
        .iter()
        .map(|conflict| conflict.name.as_str())
        .collect();
    assert_eq!(names, ["folder", "broken"]);
}

#[test]
fn what_a_link_to_a_folder_leads_to_is_not_asked_about() {
    let root = tempfile::tempdir().unwrap();
    let (source, target) = (root.path().join("folder"), root.path().join("target"));
    let outside = root.path().join("outside");
    for folder in [&source, &target, &outside] {
        std::fs::create_dir(folder).unwrap();
    }
    std::fs::write(source.join("child"), "new").unwrap();
    std::fs::write(outside.join("child"), "elsewhere").unwrap();
    let link = target.join("folder");
    #[cfg(windows)]
    crate::platform::windows_reparse_tests::junction(&link, &outside);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, link).unwrap();
    let text = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
    let conflicts = check_conflicts_real(vec![text(source)], text(target)).unwrap();
    assert_eq!(conflicts.len(), 1);
    assert!(conflicts[0].target.is_symlink && !conflicts[0].source.is_symlink);
}

#[cfg(windows)]
#[test]
fn a_link_to_a_folder_is_one_item_and_those_kept_for_old_programs_are_not_asked_about() {
    use crate::platform::{platform, windows_reparse_tests::junction, LinkTarget};
    use std::path::Path;
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir_all(target.join("source/link/child")).unwrap();
    std::fs::create_dir_all(source.join("child")).unwrap();
    // Entered, each would lead back here.
    junction(&source.join("link"), &source);
    let held = crate::systems::path_parents::HeldParents::new(&source.join("link")).unwrap();
    let link = platform()
        .track_source_item(held.directory(), &source.join("link"))
        .unwrap();
    let data = platform()
        .source_link_target(&link, &link.metadata().unwrap())
        .unwrap()
        .unwrap();
    // Hidden, system and directory.
    let hidden = LinkTarget::new(data.data().to_vec(), 0x16);
    for folder in [&source, &target.join("source")] {
        let music = folder.join("My Music");
        let held = crate::systems::path_parents::HeldParents::new(&music).unwrap();
        platform()
            .create_link(held.directory(), &music, &hidden, false)
            .unwrap();
    }
    let names = |paths: &[&Path], target: &Path| -> Vec<String> {
        let paths = paths.iter().map(|path| path.to_string_lossy().into());
        let target = target.to_string_lossy().into_owned();
        let conflicts = check_conflicts_real(paths.collect(), target).unwrap();
        conflicts.into_iter().map(|it| it.name).collect()
    };
    assert_eq!(names(&[&source], &target), ["source", "link"]);
    let (music, link) = (source.join("My Music"), source.join("link"));
    let folder = target.join("source");
    assert_eq!(names(&[&music, &link], &folder), ["My Music", "link"]);
    assert_eq!(names(&[&music], &folder), ["My Music"]);
}

#[cfg(windows)]
#[test]
fn a_broken_link_at_the_destination_is_a_conflict_on_windows_too() {
    let root = tempfile::tempdir().unwrap();
    let (source, target) = (root.path().join("source"), root.path().join("target"));
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(source.join("report.pdf"), b"source").unwrap();
    if let Err(error) =
        std::os::windows::fs::symlink_file(root.path().join("missing"), target.join("report.pdf"))
    {
        eprintln!("symbolic links unavailable: {error}");
        return;
    }
    // Publishing onto the link would be refused: the user is asked first.
    let conflicts = check_conflicts_real(
        vec![source.join("report.pdf").to_string_lossy().into_owned()],
        target.to_string_lossy().into_owned(),
    )
    .unwrap();
    assert_eq!(conflicts.len(), 1);
    assert!(conflicts[0].target.is_symlink);
}

#[cfg(target_os = "windows")]
#[test]
fn a_source_windows_reads_as_its_twin_conflicts_with_its_own_name_alone() {
    let folder = tempfile::tempdir().unwrap();
    let (source, target) = (folder.path().join("notes."), folder.path().join("target"));
    std::fs::create_dir(&target).unwrap();
    let plant = |path: &std::path::Path, size: usize| {
        std::fs::create_dir(literal(path)).unwrap();
        std::fs::write(literal(&path.join("page")), vec![1; size]).unwrap();
    };
    plant(&source, 3);
    plant(&folder.path().join("notes"), 5);
    let check = |target: &std::path::Path| {
        check_conflicts_real(
            vec![source.to_str().unwrap().to_owned()],
            target.to_str().unwrap().to_owned(),
        )
        .unwrap()
    };
    assert!(check(&target).is_empty());
    plant(&target.join("notes"), 7);
    assert!(check(&target).is_empty());
    // Its own folder: nothing to replace.
    assert!(check(folder.path()).is_empty());

    plant(&target.join("notes."), 9);
    let conflicts = check(&target);
    let found: Vec<_> = conflicts
        .iter()
        .map(|conflict| {
            let (source, target) = (&conflict.source, &conflict.target);
            (source.path.clone(), source.size, target.size)
        })
        .collect();
    let path = |path: std::path::PathBuf| path.to_str().unwrap().to_owned();
    assert_eq!(
        found,
        [
            (path(source.clone()), 3, 9),
            (path(source.join("page")), 3, 9)
        ]
    );
}
