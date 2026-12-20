use super::super::archive_iso_open::safe_iso_component;

#[test]
fn iso_extraction_rejects_path_components() {
    for name in ["", ".", "..", "../outside", "C:", "\\outside"] {
        assert!(
            safe_iso_component(name).is_err(),
            "accepted ISO name: {name}"
        );
    }
    assert_eq!(
        safe_iso_component("document.txt;1").unwrap(),
        "document.txt;1"
    );
}
