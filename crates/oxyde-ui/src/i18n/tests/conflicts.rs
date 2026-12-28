use super::*;

#[test]
fn a_folder_of_a_conflict_holds_one_item_or_several() {
    for (language, one, several) in [
        (Language::French, "élément", "éléments"),
        (Language::English, "item", "items"),
        (Language::German, "Element", "Elemente"),
        (Language::Spanish, "elemento", "elementos"),
        (Language::Italian, "elemento", "elementi"),
    ] {
        for (count, expected) in [(1, one), (2, several)] {
            let mut args = FluentArgs::new();
            args.set("count", count);
            args.set("formatted", count.to_string());
            let text = I18n::for_language(language).text_with_args(Message::ConflictItems, &args);
            let text = text.replace(['\u{2068}', '\u{2069}'], "");
            assert_eq!(text, format!("({count} {expected})"));
        }
    }
}

#[test]
fn only_french_puts_a_space_before_a_colon() {
    for language in Language::ALL {
        let text = I18n::for_language(language).before_value("Date");
        let text = text.replace(['\u{2068}', '\u{2069}'], "");
        let expected = match language {
            Language::French => "Date :",
            _ => "Date:",
        };
        assert_eq!(text, expected);
    }
}
