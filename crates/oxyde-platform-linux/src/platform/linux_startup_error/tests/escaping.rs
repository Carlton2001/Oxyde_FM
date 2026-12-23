use super::escaped;

#[test]
fn markup_characters_of_a_path_or_error_are_escaped() {
    assert_eq!(
        escaped("/tmp/<b>A & B</b>"),
        "/tmp/&lt;b&gt;A &amp; B&lt;/b&gt;"
    );
}

#[test]
fn quotes_stay_as_written_outside_markup() {
    assert_eq!(
        escaped(r#"Cannot open "a" or 'b'"#),
        r#"Cannot open "a" or 'b'"#
    );
}

#[test]
fn an_already_escaped_text_shows_as_written() {
    assert_eq!(escaped("&amp; &lt; &gt;"), "&amp;amp; &amp;lt; &amp;gt;");
}
