use super::*;

#[test]
fn only_a_phone_takes_whole_files() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::write(&source, b"content").unwrap();
    let input = File::open(&source).unwrap();
    let target = root.path().join("target");
    assert!(send(&source, &input, &target, 7, false, &mut |_| Ok(()))
        .unwrap()
        .is_none());
    assert!(!target.exists());
    assert!(bring(&input).is_none());
}
