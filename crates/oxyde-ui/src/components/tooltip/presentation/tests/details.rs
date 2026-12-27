use super::*;
use crate::components::tooltip::FileInfo;

fn folder(counts: Option<(u64, u64)>) -> FileInfo {
    FileInfo {
        type_label: "Folder".into(),
        location: None,
        extra: Vec::new(),
        notice: Vec::new(),
        network: None,
        size: (2048, true, counts.is_some()),
        counts,
        mode: None,
        date: 0,
    }
}

#[::core::prelude::v1::test]
fn only_a_measured_folder_tells_what_it_holds_right_after_its_size() {
    let i18n = crate::i18n::I18n::for_language(crate::i18n::Language::English);
    let lines = |counts| -> Vec<String> {
        file_detail_lines(&folder(counts), &i18n, Default::default())
            .iter()
            .map(|line| line.replace(['\u{2068}', '\u{2069}'], ""))
            .collect()
    };
    let measured = lines(Some((12, 1)));
    assert_eq!(
        measured[1..3],
        ["Size: 2.0 KB", "Contains: 12 files, 1 folder"]
    );
    assert_eq!(lines(Some((0, 0)))[2], "Contains: 0 files, 0 folders");
    let unknown = lines(None);
    assert_eq!(unknown.len(), measured.len() - 1);
    assert!(unknown.iter().all(|line| !line.starts_with("Contains")));
}
