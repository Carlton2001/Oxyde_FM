use super::*;

#[test]
fn verbatim_paths_keep_trailing_dots_and_spaces() {
    let verbatim = r"\\?\C:\d\foo.";
    assert_eq!(validate_path(verbatim).unwrap(), PathBuf::from(verbatim));
    assert_eq!(
        validate_path(r"C:\d\foo.").unwrap(),
        PathBuf::from(r"C:\d\foo")
    );
}

#[test]
fn a_name_win32_reads_as_its_twin_is_refused() {
    for twin in [r"C:\d\notes.", r"C:\d\notes ", "C:/d/notes. ."] {
        let error = check_last_name(twin).unwrap_err().to_string();
        assert!(error.ends_with(twin), "{error}");
    }
    for path in [
        r"C:\d\notes",
        r"C:\d.\notes",
        r"\\?\C:\d\notes.",
        r"C:\",
        r"C:\d\..",
    ] {
        check_last_name(path).unwrap();
    }
}
