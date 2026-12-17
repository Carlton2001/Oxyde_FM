use super::{REGEX, WILDCARDS};

#[test]
fn every_pattern_listed_is_one_after_a_letter() {
    for (pattern, _) in REGEX.into_iter().flatten() {
        let typed = format!("a{pattern}");
        assert!(regex::Regex::new(&typed).is_ok(), "{typed}");
    }
    for (pattern, _) in WILDCARDS.into_iter().flatten() {
        assert!(glob::Pattern::new(&format!("a{pattern}")).is_ok());
    }
}
