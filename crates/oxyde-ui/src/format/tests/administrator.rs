use super::{error_detail, Language};
use crate::i18n::{I18n, Message};
use crate::platform::AdministratorError;

#[test]
fn what_stopped_an_administrator_is_told_in_words() {
    let detail = || "0x80070005".to_string();
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        for (error, message) in [
            (
                AdministratorError::Unavailable(detail()),
                Message::AdministratorUnavailable,
            ),
            (
                AdministratorError::Refused(detail()),
                Message::AdministratorRefused,
            ),
            (
                AdministratorError::Lost(detail()),
                Message::AdministratorTransferLost,
            ),
        ] {
            let wrapped = format!("Cannot copy \"a\" to \"b\": {error}");
            for text in [error.to_string(), wrapped] {
                assert_eq!(error_detail(&text, &i18n), i18n.text(message).as_ref());
            }
        }
    }
}

#[test]
fn an_item_whose_name_is_not_known_is_told_with_its_path() {
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let error = AdministratorError::Unnamed(r"C:\Tools\a.txt".into());
        let told = error_detail(&format!("Cannot copy \"a\" to \"b\": {error}"), &i18n);
        assert!(told.contains(r"C:\Tools\a.txt"), "{told}");
        assert!(
            !told.contains("not known") && !told.contains("Cannot copy"),
            "{told}"
        );
    }
}
