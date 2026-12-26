use super::*;

#[test]
fn only_a_failure_nothing_else_explains_is_put_down_to_a_conversion() {
    let explained = |error: &io::Error, converts| explain_if("a".into(), error, || converts);
    // What GVfs answers for a photo or a video the iPhone did not convert.
    let unreadable = io::Error::other("Input/output error");
    let told = explained(&unreadable, true);
    assert!(told.starts_with("a ("), "{told}");
    assert!(told.contains(DEVICE_CONVERSION), "{told}");
    assert_eq!(explained(&unreadable, false), "a");
    for kind in [
        ErrorKind::NotFound,
        ErrorKind::StorageFull,
        ErrorKind::NotConnected,
        ErrorKind::Interrupted,
    ] {
        assert_eq!(explained(&kind.into(), true), "a", "{kind:?}");
    }
}
