use super::{assign, parse, Names};

fn rows(names: &[&str]) -> Vec<(usize, String)> {
    names
        .iter()
        .enumerate()
        .map(|(row, name)| (row * 2, (*name).to_owned()))
        .collect()
}

#[test]
fn a_list_of_names_follows_the_rows_shown() {
    let names = parse("\u{feff}one.txt\r\n\r\ntwo.txt\r\nthree.txt\r\n");
    assert_eq!(
        names,
        Names::Ordered(vec!["one.txt".into(), "two.txt".into(), "three.txt".into()])
    );
    let (given, ignored, short) = assign(names, &rows(&["a", "b"]));
    assert_eq!(given, [(0, "one.txt".into()), (2, "two.txt".into())]);
    assert_eq!((ignored, short), (1, 0));
    let (given, ignored, short) = assign(parse("x"), &rows(&["a", "b"]));
    assert_eq!((given.len(), ignored, short), (1, 0, 1));
}

#[test]
fn pairs_are_matched_by_name_whatever_their_order() {
    let text = "b.jpg\tB 2.jpg\na.jpg\tA 1.jpg\nzz.jpg\tnone.jpg\n";
    let (given, ignored, short) = assign(parse(text), &rows(&["a.jpg", "b.jpg", "c.jpg"]));
    assert_eq!(given, [(2, "B 2.jpg".into()), (0, "A 1.jpg".into())]);
    assert_eq!((ignored, short), (1, 0));
}

#[test]
fn a_spreadsheet_export_is_read_without_its_quotes() {
    let text = "\"a; b.txt\";\"say \"\"hi\"\".txt\"\nc.txt; d.txt";
    assert_eq!(
        parse(text),
        Names::Matched(vec![
            ("a; b.txt".into(), "say \"hi\".txt".into()),
            ("c.txt".into(), "d.txt".into()),
        ])
    );
    // A semicolon in only some names is part of them.
    assert_eq!(
        parse("a;b.txt\nc.txt"),
        Names::Ordered(vec!["a;b.txt".into(), "c.txt".into()])
    );
}

#[test]
fn pairs_repeating_a_name_go_to_its_rows_in_the_order_shown() {
    let text = "cover.jpg\ta.jpg\ncover.jpg\tb.jpg\ncover.jpg\tc.jpg";
    let (given, ignored, short) = assign(parse(text), &rows(&["cover.jpg", "cover.jpg"]));
    assert_eq!(given, [(0, "a.jpg".into()), (2, "b.jpg".into())]);
    assert_eq!((ignored, short), (1, 0));
}
