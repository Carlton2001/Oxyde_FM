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
            let found = i18n.text_with_args(Message::OpsFound, &args);
            let found = found.replace(['\u{2068}', '\u{2069}'], "");
            let noun = if count == 1 { item } else { items };
            assert!(
                count == 0 || found.starts_with(&format!("{number} {noun} ")),
                "{language:?}, count={count}: {found}",
            );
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

#[test]
fn an_interrupted_restoration_counts_both_sides() {
    for (language, one_back, three_back) in [
        (
            Language::French,
            "Restauration interrompue : 1 élément restauré, 3 restants.",
            "Restauration interrompue : 3 éléments restaurés, 1 restant.",
        ),
        (
            Language::English,
            "Restoration interrupted: 1 item restored, 3 remain.",
            "Restoration interrupted: 3 items restored, 1 remains.",
        ),
        (
            Language::German,
            "Wiederherstellung unterbrochen: 1 Element wiederhergestellt, 3 verbleiben.",
            "Wiederherstellung unterbrochen: 3 Elemente wiederhergestellt, 1 verbleibt.",
        ),
        (
            Language::Spanish,
            "Restauración interrumpida: 1 elemento restaurado, 3 pendientes.",
            "Restauración interrumpida: 3 elementos restaurados, 1 pendiente.",
        ),
        (
            Language::Italian,
            "Ripristino interrotto: 1 elemento ripristinato, 3 rimanenti.",
            "Ripristino interrotto: 3 elementi ripristinati, 1 rimanente.",
        ),
    ] {
        let i18n = I18n::for_language(language);
        for (restored, left, expected) in [(1, 3, one_back), (3, 1, three_back)] {
            let mut args = FluentArgs::new();
            args.set("restored", restored);
            args.set("number", restored.to_string());
            args.set("left", left);
            args.set("left_number", left.to_string());
            let text = i18n.text_with_args(Message::TrashRestoreStopped, &args);
            let text = text.replace(['\u{2068}', '\u{2069}'], "");
            assert_eq!(text, expected);
        }
    }
}
