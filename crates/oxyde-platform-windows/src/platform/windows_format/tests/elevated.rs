use super::*;

#[test]
fn requests_travel_as_hexadecimal() {
    let bytes = r#"{"root":"F:\\","label":"Clé"}"#.as_bytes();
    assert!(hex(bytes).bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(unhex(&hex(bytes)).as_deref(), Some(bytes));
    assert_eq!(unhex("abc"), None);
    assert_eq!(unhex("zz"), None);
}

#[test]
fn stages_travel_by_name() {
    for stage in [
        FormatStage::Preparing,
        FormatStage::Verifying,
        FormatStage::Formatting,
        FormatStage::Finishing,
    ] {
        assert_eq!(stage_from(stage_name(stage)), Some(stage));
    }
    assert_eq!(stage_from("other"), None);
}
