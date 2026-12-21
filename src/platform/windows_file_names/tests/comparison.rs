use super::*;
use crate::platform::platform;
#[test]
fn directory_rules_use_native_unicode_case_without_expanding_names() {
    let root = tempfile::tempdir().unwrap();
    let directory = platform()
        .hold_resolved_operation_directory(root.path())
        .unwrap();
    let rules = platform().file_name_rules(&directory).unwrap();
    assert_eq!(
        rules.key(OsStr::new("École.txt")),
        rules.key(OsStr::new("école.txt"))
    );
    assert_eq!(
        rules.key(OsStr::new("Report.txt")),
        rules.key(OsStr::new("report.txt"))
    );
    assert_ne!(
        rules.key(OsStr::new("straße.txt")),
        rules.key(OsStr::new("strasse.txt"))
    );
}
