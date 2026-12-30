use super::{in_path, unquoted, uri};

#[test]
fn a_quoted_program_loses_its_quotes() {
    assert_eq!(
        unquoted("\"/home/me/.local/lib/oxyde/current/bin/oxyde\""),
        "/home/me/.local/lib/oxyde/current/bin/oxyde"
    );
    assert_eq!(
        unquoted("\"/opt/my \\\"apps\\\"/oxyde\""),
        "/opt/my \"apps\"/oxyde"
    );
}

#[test]
fn a_plain_program_is_kept() {
    assert_eq!(unquoted("/usr/bin/oxyde"), "/usr/bin/oxyde");
    assert_eq!(unquoted("oxyde"), "oxyde");
}

#[test]
fn a_bare_program_is_found_in_path() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("oxyde");
    std::fs::write(&program, b"").unwrap();
    let path = std::env::join_paths(["relative", "/nonexistent", &folder.path().to_string_lossy()])
        .unwrap();
    assert_eq!(in_path("oxyde", Some(&path)), Some(program));
    assert_eq!(in_path("missing", Some(&path)), None);
    assert_eq!(in_path("bin/oxyde", Some(&path)), None);
    assert_eq!(
        in_path("/usr/bin/oxyde", None),
        Some("/usr/bin/oxyde".into())
    );
}

#[test]
fn a_name_outside_utf_8_reaches_its_own_file() {
    let Some(gio) = super::gio() else {
        eprintln!("skipped: GIO is unavailable");
        return;
    };
    let given = |path: &str| uri(gio, path).map(|uri| uri.into_string().unwrap());
    assert_eq!(given("/t/\u{e9} a.sh").unwrap(), "file:///t/%C3%A9%20a.sh");
    // Not `setupE9.sh`, another file.
    assert_eq!(given("/t/setup\0E9.sh").unwrap(), "file:///t/setup%E9.sh");
    assert!(given("/t/setup\0ZZ.sh").is_err());
}
