use super::*;
use crate::ui::i18n::Language;
use std::collections::HashSet;

fn named_parts() -> Vec<Part> {
    let fields = FAMILIES.iter().flat_map(|(_, fields)| fields.iter());
    let fields: HashSet<&Field> = fields.collect();
    let mut parts: Vec<Part> = fields.into_iter().map(|field| part(*field)).collect();
    parts.extend([Part::Current, counter()]);
    parts
}

/// A name typed or pasted in a template must stand for one value only, and come back.
#[test]
fn every_value_has_its_own_name_in_each_language() {
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let mut seen = HashSet::new();
        for part in named_parts() {
            let name = i18n.name(&part).unwrap();
            assert!(!name.contains(['‹', '›']), "{name}");
            assert_eq!(i18n.part(&name), Some(part), "{language:?} {name}");
            assert!(seen.insert(name.clone()), "{language:?} {name}");
        }
    }
}

#[test]
fn every_field_is_in_a_family() {
    let fields: Vec<Field> = FAMILIES
        .iter()
        .flat_map(|(_, fields)| fields.iter().copied())
        .collect();
    assert_eq!(fields.iter().collect::<HashSet<_>>().len(), 33);
}

#[test]
fn sections_open_for_the_kinds_of_files_listed() {
    let open = |extensions: &[&str]| families_of(extensions.iter().copied());
    assert_eq!(open(&["txt", ""]), [true, false, false, false]);
    assert_eq!(open(&["JPG", "xmp", "mov"]), [true, true, false, false]);
    assert_eq!(open(&["mp3", "pdf"]), [true, false, true, true]);
}

#[test]
fn a_size_is_typed_in_kibibytes() {
    let test = with_operand(&Test::AtLeast(0), Field::Size, " 200 ");
    assert_eq!(test, Test::AtLeast(200 * 1024));
    assert_eq!(operand(&test, Field::Size).as_deref(), Some("200"));
    let test = with_operand(&Test::Below(0), Field::Width, "800");
    assert_eq!(test, Test::Below(800));
    assert_eq!(operand(&Test::Present, Field::Width), None);
}

#[test]
fn new_rules_keep_their_kind() {
    for kind in Kind::ALL {
        assert_eq!(Kind::of(&kind.action()), kind);
    }
    let action = Action::RemoveFirst(4);
    assert!(removals(&action).contains(&action));
}

#[test]
fn a_closed_rule_says_what_it_does() {
    let i18n = I18n::for_language(Language::French);
    let rule = Rule::new(Action::Suffix(vec![
        Part::Text("-".into()),
        part(Field::Taken),
    ]));
    assert_eq!(
        summary(&rule, &i18n).replace(['\u{2068}', '\u{2069}'], ""),
        "À la fin « -‹Date de prise de vue› »"
    );
    let rule = Rule::new(Kind::Replace.action());
    assert_eq!(summary(&rule, &i18n), "Rien à rechercher");
}
