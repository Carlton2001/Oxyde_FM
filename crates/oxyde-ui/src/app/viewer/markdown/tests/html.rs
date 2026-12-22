use super::*;

#[test]
fn tags_comments_and_text_split_in_order() {
    let tokens = tokens("a <b class=\"x > y\">b</b><!-- c --> 1 < 2 <br/>");
    assert_eq!(tokens[0], Token::Text("a "));
    let Token::Tag(open) = &tokens[1] else {
        panic!("tag")
    };
    assert_eq!(open.name, "b");
    assert!(!open.closing);
    assert_eq!(open.attribute("class").as_deref(), Some("x > y"));
    assert_eq!(tokens[2], Token::Text("b"));
    assert!(matches!(&tokens[3], Token::Tag(tag) if tag.name == "b" && tag.closing));
    assert_eq!(tokens[4], Token::Comment);
    assert_eq!(tokens[5], Token::Text(" 1 < 2 "));
    assert!(matches!(&tokens[6], Token::Tag(tag) if tag.name == "br"));
}

#[test]
fn attributes_and_entities_decode() {
    let Token::Tag(tag) =
        &tokens("<img src='a b.png' width=50 alt=\"&lt;x&gt; &amp; &#233;\" hidden>")[0]
    else {
        panic!("tag")
    };
    assert_eq!(tag.attribute("SRC").as_deref(), Some("a b.png"));
    assert_eq!(tag.attribute("width").as_deref(), Some("50"));
    assert_eq!(tag.attribute("alt").as_deref(), Some("<x> & é"));
    assert_eq!(tag.attribute("hidden").as_deref(), Some(""));
    assert_eq!(tag.attribute("missing"), None);
    assert_eq!(
        decode_entities("&copy; &unknown; & &#x1F642;"),
        "© &unknown; & 🙂"
    );
}

#[test]
fn an_unterminated_comment_runs_to_the_end() {
    assert_eq!(tokens("x <!-- open"), [Token::Text("x "), Token::Comment]);
}

#[test]
fn entity_names_stop_after_32_bytes() {
    let long = format!("&{};", "a".repeat(32));
    assert_eq!(decode_entities(&long), long);
    assert_eq!(decode_entities("&#x41;&é;&#66;"), "A&é;B");
    // Ampersands without a `;` stay literal, in time linear in their number.
    let ampersands = "&".repeat(200_000);
    let started = std::time::Instant::now();
    assert_eq!(decode_entities(&ampersands), ampersands);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}
