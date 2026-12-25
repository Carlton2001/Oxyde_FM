use super::*;
use crate::i18n::Language;
use oxyde_platform_api::models::FileEntry;
use std::sync::Arc;

#[::core::prelude::v1::test]
fn the_selection_is_told_by_what_it_holds() {
    let entry = |name: &str, is_dir| FileEntry {
        name: name.into(),
        path: format!("/{name}"),
        size: 1024,
        is_dir,
        ..Default::default()
    };
    let files = Arc::new(vec![entry("a", true), entry("b", false), entry("c", false)]);
    let i18n = I18n::for_language(Language::English);
    let told = |names: &[&str]| {
        let mut tab = TabState::new("tab".into(), "/".into());
        tab.files = files.clone();
        tab.cached_filtered_files = files.clone();
        for name in names {
            tab.selected_paths.insert(format!("/{name}"));
        }
        selected(&tab.selection_snapshot(), &i18n)
            // Without the marks Fluent puts around values.
            .map(|text| text.replace(['\u{2068}', '\u{2069}'], ""))
    };
    assert_eq!(told(&[]), None);
    // An entry the filters hide is not counted.
    assert_eq!(told(&["hidden"]), None);
    for (names, expected) in [
        (&["b", "c"][..], "2 files selected"),
        (&["a"], "1 folder selected"),
        (&["a", "b"], "1 folder and 1 file selected"),
    ] {
        let text = told(names).unwrap();
        assert_eq!(text.split(" (").next(), Some(expected), "{text}");
    }
}
