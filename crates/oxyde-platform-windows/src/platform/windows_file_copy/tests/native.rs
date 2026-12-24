use super::*;
use crate::systems::copy_durability;

fn copy_held(source: &Path, held: &File, destination: &Path) -> io::Result<()> {
    let parent =
        super::super::windows_file_moves::hold_parent(destination.parent().unwrap()).unwrap();
    copy(
        source,
        destination,
        Some(held),
        &parent,
        &mut |_| Ok(()),
        &mut |_, _, _| {},
        &mut |_| Ok(()),
    )
}

#[test]
fn only_a_deferred_copy_leaves_its_device_flush_to_the_batch() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::write(&source, vec![3; 200_000]).unwrap();
    std::fs::write(root.path().join("source:mark"), b"stream").unwrap();
    let held = File::open(&source).unwrap();
    copy_held(&source, &held, &root.path().join("alone")).unwrap();
    let deferral = copy_durability::defer();
    assert!(!deferral.left());
    copy_held(&source, &held, &root.path().join("batch")).unwrap();
    assert!(deferral.left());
    for name in ["alone", "batch"] {
        assert_eq!(
            std::fs::read(root.path().join(name)).unwrap(),
            vec![3; 200_000]
        );
        assert_eq!(
            std::fs::read(root.path().join(format!("{name}:mark"))).unwrap(),
            b"stream"
        );
    }
}

#[test]
fn a_source_name_leading_to_another_file_than_the_held_one_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let verified = root.path().join("verified");
    let other = root.path().join("other");
    std::fs::write(&verified, b"verified").unwrap();
    std::fs::write(&other, b"substituted").unwrap();
    let held = File::open(&verified).unwrap();
    let error = copy_held(&other, &held, &root.path().join("copy")).unwrap_err();
    assert!(error.to_string().contains("source changed"), "{error}");
    // Stopped before the first byte; its owner removes the output.
    assert_ne!(
        std::fs::read(root.path().join("copy")).unwrap_or_default(),
        b"substituted"
    );
}

#[test]
fn long_and_relative_looking_paths_are_resolved_once() {
    let root = tempfile::tempdir().unwrap();
    let plain = root.path().to_path_buf();
    let verbatim = super::super::windows_final_path::canonicalize(&plain).unwrap();
    assert!(matches!(
        resolved(&verbatim).unwrap(),
        std::borrow::Cow::Borrowed(_)
    ));
    assert_eq!(resolved(&plain).unwrap(), verbatim);
}
