use super::path_start;

#[test]
fn backslash_starts_a_path_under_windows_only() {
    for windows in [false, true] {
        assert!(path_start("/", windows));
        assert!(path_start("~", windows));
        assert!(!path_start("a", windows));
    }
    assert!(path_start("\\", true));
    assert!(!path_start("\\", false));
}
