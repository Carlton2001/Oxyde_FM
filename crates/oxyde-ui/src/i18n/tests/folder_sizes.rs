use super::*;

#[test]
fn folder_size_notices_keep_three_explicit_sentence_lines_in_every_language() {
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        for message in [
            Message::FolderSizeProvisionalDescription,
            Message::ToolSizesDescription,
        ] {
            let text = i18n.text(message);
            let lines: Vec<_> = text.lines().collect();
            assert_eq!(lines.len(), 3, "{language:?}: {text}");
            assert!(lines
                .iter()
                .all(|line| !line.is_empty() && line.ends_with('.')));
        }
    }
}
