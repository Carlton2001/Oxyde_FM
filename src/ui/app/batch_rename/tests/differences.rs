use super::*;

fn shown(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let (gone, come) = differences(old, new);
    let texts = |name: &str, parts: Vec<Range<usize>>| {
        let parts = parts.into_iter();
        parts.map(|part| name[part].to_owned()).collect()
    };
    (texts(old, gone), texts(new, come))
}

fn texts(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| text.to_string()).collect()
}

#[test]
fn each_change_is_shown_where_it_is() {
    assert_eq!(
        shown("PROJET_ÉTÉ_01.txt", "Doc ÉTÉ_01 001.txt"),
        (texts(&["PROJET_"]), texts(&["Doc ", " 001"]))
    );
    assert_eq!(
        shown("Martin, Léa.txt", "Léa Martin.txt").1,
        texts(&["Léa "])
    );
}

#[test]
fn changes_around_a_separator_are_one() {
    assert_eq!(
        shown("IMG_FORT.JPG", "fort_960.JPG"),
        (texts(&["IMG_FORT"]), texts(&["fort_960"]))
    );
}

#[test]
fn a_word_that_grows_shows_only_its_new_part() {
    assert_eq!(
        shown("photo.jpg", "maphoto.jpg"),
        (texts(&[]), texts(&["ma"]))
    );
    assert_eq!(shown("a1.txt", "a001.txt"), (texts(&[]), texts(&["00"])));
}

#[test]
fn equal_and_unrelated_names() {
    assert_eq!(shown("a.txt", "a.txt"), (texts(&[]), texts(&[])));
    assert_eq!(shown("été", "東京"), (texts(&["été"]), texts(&["東京"])));
    assert_eq!(shown("", "x"), (texts(&[]), texts(&["x"])));
}
