use super::*;

fn lookup(name: &str) -> Option<String> {
    match name.to_ascii_uppercase().as_str() {
        "LOCALAPPDATA" => Some(r"C:\Users\a\AppData\Local".into()),
        "HOME" => Some("/home/a".into()),
        "EMPTY" => Some(String::new()),
        _ => None,
    }
}

#[::core::prelude::v1::test]
fn percent_names_expand_when_defined_and_stay_otherwise() {
    let expand = |text| expand_percent(text, lookup);
    assert_eq!(
        expand(r"%LOCALAPPDATA%\Temp"),
        r"C:\Users\a\AppData\Local\Temp"
    );
    assert_eq!(
        expand(r"%localappdata%\Temp"),
        r"C:\Users\a\AppData\Local\Temp"
    );
    assert_eq!(expand(r"C:\%EMPTY%x"), r"C:\x");
    assert_eq!(expand(r"C:\100%"), r"C:\100%");
    assert_eq!(expand(r"C:\%%\a"), r"C:\%%\a");
    assert_eq!(expand(r"C:\%NOPE%\a"), r"C:\%NOPE%\a");
    // The closing `%` of an undefined name may open a defined one.
    assert_eq!(
        expand(r"%NOPE%LOCALAPPDATA%"),
        r"%NOPEC:\Users\a\AppData\Local"
    );
    assert_eq!(expand("été %HOME%/é"), "été /home/a/é");
}

#[::core::prelude::v1::test]
fn dollar_names_expand_bare_or_braced_when_defined() {
    let expand = |text| expand_dollar(text, lookup);
    assert_eq!(expand("$HOME/Documents"), "/home/a/Documents");
    assert_eq!(expand("${HOME}x/é"), "/home/ax/é");
    assert_eq!(expand("$HOMEx"), "$HOMEx");
    assert_eq!(expand("/a/$NOPE/b"), "/a/$NOPE/b");
    assert_eq!(expand("/a/$1/${HOME"), "/a/$1/${HOME");
    assert_eq!(expand("/prix $ 5"), "/prix $ 5");
    assert_eq!(expand("$$HOME"), "$/home/a");
}

#[::core::prelude::v1::test]
fn addresses_keep_their_encoded_characters() {
    for text in ["smb://server/a%20b%20c", "search://$HOME", "::{20D04FE0}"] {
        assert_eq!(expand_variables(text), text);
    }
}
