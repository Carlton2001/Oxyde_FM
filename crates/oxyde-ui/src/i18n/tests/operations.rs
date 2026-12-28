use super::*;

#[test]
fn operation_item_labels_select_by_numeric_count() {
    for (language, item, items, affected, affecteds) in [
        (
            Language::French,
            "élément",
            "éléments",
            "Élément concerné",
            "Éléments concernés",
        ),
        (
            Language::English,
            "item",
            "items",
            "Item involved",
            "Items involved",
        ),
        (
            Language::German,
            "Element",
            "Elemente",
            "Betroffenes Element",
            "Betroffene Elemente",
        ),
        (
            Language::Spanish,
            "elemento",
            "elementos",
            "Elemento de la operación",
            "Elementos de la operación",
        ),
        (
            Language::Italian,
            "elemento",
            "elementi",
            "Elemento interessato",
            "Elementi interessati",
        ),
    ] {
        let i18n = I18n::for_language(language);
        for count in [0, 1, 2, 1000] {
            let number = crate::format::format_number(count as u64, language);
            let mut args = FluentArgs::new();
            args.set("count", count);
            args.set("done", "1");
            args.set("total", number.clone());
            args.set("number", number.clone());
            for (message, expected) in [
                (
                    Message::OpsItems,
                    format!("1 / {number} {}", if count == 1 { item } else { items }),
                ),
                (
                    Message::OpsAffectedItems,
                    format!(
                        "{} ({number})",
                        if count == 1 { affected } else { affecteds }
                    ),
                ),
            ] {
                assert_eq!(
                    i18n.text_with_args(message, &args)
                        .replace(['\u{2068}', '\u{2069}'], ""),
                    expected,
                    "{language:?}, count={count}",
                );
            }
        }
    }
}

#[test]
fn the_way_back_from_the_trash_speaks_of_one_item_or_of_several() {
    for (language, one, several) in [
        (Language::French, "le restaurer", "les restaurer"),
        (Language::English, "restore it", "restore them"),
        (Language::German, "können es", "können sie"),
        (Language::Spanish, "restaurarlo desde", "restaurarlos desde"),
        (Language::Italian, "ripristinarlo", "ripristinarli"),
    ] {
        let i18n = I18n::for_language(language);
        for (count, expected) in [(1, one), (2, several), (1000, several)] {
            let mut args = FluentArgs::new();
            args.set("count", count);
            let text = i18n.text_with_args(Message::DeleteRestoreHint, &args);
            assert!(text.contains(expected), "{language:?}, {count}: {text}");
        }
    }
}
