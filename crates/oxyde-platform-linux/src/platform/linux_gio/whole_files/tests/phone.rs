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

#[test]
fn a_file_just_sent_is_asked_for_again_then_named_in_the_error() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("target");
    std::fs::write(&target, b"content").unwrap();
    let mut asked = 0;
    let output = sent(&target, &mut || {
        asked += 1;
        if asked < 3 {
            return Err(io::ErrorKind::NotFound.into());
        }
        File::open(&target)
    });
    assert!(output.is_ok());
    assert_eq!(asked, 3);
    let error = sent(&target, &mut || Err(io::ErrorKind::NotFound.into())).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(error.to_string().contains(target.to_str().unwrap()));
    assert!(target.exists());
}
