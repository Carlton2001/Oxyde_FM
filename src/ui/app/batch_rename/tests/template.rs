use super::*;
use oxyde_lib::commands::batch_rename::{CounterStyle, DateFormat, Field, Missing};

struct Plain;

impl Names for Plain {
    fn name(&self, part: &Part) -> Option<String> {
        match part {
            Part::Date { .. } => Some("Date".into()),
            Part::Counter { .. } => Some("No".into()),
            _ => None,
        }
    }

    fn part(&self, name: &str) -> Option<Part> {
        match name {
            "Date" => Some(date(DateFormat::Iso)),
            "No" => Some(counter()),
            _ => None,
        }
    }
}

fn date(format: DateFormat) -> Part {
    Part::Date {
        field: Field::Taken,
        format,
        pattern: String::new(),
        missing: Missing::Error,
    }
}

fn counter() -> Part {
    Part::Counter {
        start: 1,
        step: 1,
        width: 3,
        style: CounterStyle::Digits,
    }
}

fn text(text: &str) -> Part {
    Part::Text(text.into())
}

/// `été ‹Date›_‹Date›`, the second date in another format.
fn template() -> Template {
    let parts = [
        text("été "),
        date(DateFormat::Year),
        text("_"),
        date(DateFormat::Compact),
    ];
    Template::new(&parts, false, &Plain)
}

#[test]
fn parts_come_back_as_they_were() {
    let shown = template();
    assert_eq!(shown.text(), "été ‹Date›_‹Date›");
    assert_eq!(
        shown.parts(),
        [
            text("été "),
            date(DateFormat::Year),
            text("_"),
            date(DateFormat::Compact)
        ]
    );
}

#[test]
fn values_keep_their_options_while_the_text_moves() {
    let mut shown = template();
    assert_eq!(shown.edit("un été ‹Date› et ‹Date›", &Plain), None);
    assert_eq!(
        shown.parts(),
        [
            text("un été "),
            date(DateFormat::Year),
            text(" et "),
            date(DateFormat::Compact)
        ]
    );
}

#[test]
fn erasing_into_a_name_removes_it_whole() {
    let mut shown = template();
    let corrected = shown.edit("été ‹Date›_‹Date", &Plain);
    let expected = "été ‹Date›_";
    assert_eq!(corrected, Some((expected.into(), expected.len())));
    assert_eq!(shown.parts()[1], date(DateFormat::Year));
    let corrected = shown.edit("été Date›_", &Plain);
    assert_eq!(corrected, Some(("été _".into(), "été ".len())));
    assert_eq!(shown.parts(), [text("été _")]);
}

#[test]
fn typing_inside_a_name_writes_after_it() {
    let mut shown = template();
    let corrected = shown.edit("été ‹Dxate›_‹Date›", &Plain);
    let before = "été ‹Date›x";
    assert_eq!(corrected, Some((format!("{before}_‹Date›"), before.len())));
    assert_eq!(shown.values().count(), 2);
}

/// `‹Date›` and `‹Durée›` start alike: which characters were typed is ambiguous.
struct Alike;

impl Names for Alike {
    fn name(&self, part: &Part) -> Option<String> {
        Some(match part {
            Part::Counter { .. } => "Durée".into(),
            _ => Plain.name(part)?,
        })
    }

    fn part(&self, name: &str) -> Option<Part> {
        match name {
            "Durée" => Some(counter()),
            _ => Plain.part(name),
        }
    }
}

#[test]
fn a_name_put_before_one_that_starts_alike_cuts_neither() {
    let parts = [date(DateFormat::Year), text(" fin")];
    let mut shown = Template::new(&parts, false, &Alike);
    assert_eq!(shown.edit("‹Durée›‹Date› fin", &Alike), None);
    assert_eq!(shown.inserted(), Some(0));
    assert_eq!(
        shown.parts(),
        [counter(), date(DateFormat::Year), text(" fin")]
    );
    // Taken out again, the other keeps its options.
    assert_eq!(shown.edit("‹Date› fin", &Alike), None);
    assert_eq!(shown.parts(), parts);
}

#[test]
fn inserted_names_become_values_and_unknown_ones_stay_text() {
    let mut shown = Template::default();
    assert_eq!(shown.edit("‹No› ‹Autre›", &Plain), None);
    assert_eq!(shown.parts(), [counter(), text(" ‹Autre›")]);
    shown.edit("", &Plain);
    assert_eq!(shown.parts(), []);
}

#[test]
fn captures_are_read_only_where_a_pattern_gives_them() {
    let mut shown = Template::default();
    shown.edit("$2 ${nom}-$$5$", &Plain);
    assert_eq!(shown.parts(), [text("$2 ${nom}-$$5$")]);
    shown.set_captures(true);
    let parts = shown.parts();
    assert_eq!(
        parts,
        [
            Part::Capture("2".into()),
            text(" "),
            Part::Capture("nom".into()),
            text("-$5$"),
        ]
    );
    let again = Template::new(&parts, true, &Plain);
    assert_eq!(again.parts(), parts);
}
