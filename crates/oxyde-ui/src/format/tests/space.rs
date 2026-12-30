use super::{error_detail, Language};
use crate::i18n::{I18n, Message};
use oxyde_core::models::error::NotEnoughSpace;
use std::path::Path;

#[test]
fn a_volume_out_of_room_tells_what_is_missing_in_every_language() {
    const GIB: u64 = 1 << 30;
    let folder = Path::new("/media/key");
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let full = i18n.text(Message::SystemErrorDiskFull);
        let missing = NotEnoughSpace::new(folder, 12 * GIB, 3 * GIB);
        let shown = error_detail(&missing.to_string(), &i18n);
        let lines: Vec<_> = shown.lines().collect();
        assert_eq!(lines[0], full.as_ref());
        for (line, amount) in lines[1..].iter().zip(["12", "3", "9"]) {
            assert!(line.contains(amount) && !line.contains("{$"), "{line}");
        }
        assert_eq!(lines.len(), 4);
        // Room that other operations are about to take.
        let missing = NotEnoughSpace::beside(folder, 2 * GIB, 3 * GIB, 5 * GIB);
        let shown = error_detail(&missing.to_string(), &i18n);
        let lines: Vec<_> = shown.lines().skip(1).collect();
        assert_eq!(lines.len(), 4);
        for (line, amount) in lines.iter().zip(["2", "5", "3", "4"]) {
            assert!(line.contains(amount) && !line.contains("{$"), "{line}");
        }
        // As Undo tells it.
        let undone = oxyde_core::models::CommandError::IoError(missing.to_string());
        let (_, detail) = crate::errors::undo_failure(&undone);
        assert_eq!(error_detail(&detail, &i18n), shown);
        // A quota, whose numbers explain nothing, and what else went wrong.
        let quota = NotEnoughSpace::new(folder, 1, 2).to_string();
        assert_eq!(error_detail(&quota, &i18n), full.as_ref());
        let more = format!("{quota}; Cannot remove \"/media/key/a\"");
        assert_eq!(error_detail(&more, &i18n), full.as_ref());
    }
}
