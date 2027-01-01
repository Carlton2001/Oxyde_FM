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
fn a_listed_name_is_kept_and_reached_as_it_is() {
    for (path, reached) in [
        (r"C:\d\notes.", r"\\?\C:\d\notes."),
        (r"C:\d.\notes", r"\\?\C:\d.\notes"),
        ("C:/d/notes ", r"\\?\C:\d\notes "),
        (r"\\server\share\notes.", r"\\?\UNC\server\share\notes."),
        (r"C:\d\notes", r"C:\d\notes"),
        (r"\\?\C:\d\notes.", r"\\?\C:\d\notes."),
        (r"C:\", r"C:\"),
    ] {
        let item = validate_item(path).unwrap();
        assert_eq!(item.as_os_str(), path);
        assert_eq!(literal(&item).as_os_str(), reached);
    }
    assert!(validate_item("notes.").is_err());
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
