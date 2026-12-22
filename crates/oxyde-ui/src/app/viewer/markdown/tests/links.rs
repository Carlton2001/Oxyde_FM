use super::*;

#[test]
fn destinations_map_to_what_a_click_does() {
    let document = "/docs/guide/readme.md";
    assert_eq!(
        LinkAction::parse("#été%20x", document),
        Some(LinkAction::Anchor("été x".into()))
    );
    assert_eq!(
        LinkAction::parse("https://example.org/a?b#c", document),
        Some(LinkAction::External("https://example.org/a?b#c".into()))
    );
    assert_eq!(
        LinkAction::parse("www.example.org", document),
        Some(LinkAction::External("https://www.example.org".into()))
    );
    assert_eq!(
        LinkAction::parse("me@example.org", document),
        Some(LinkAction::External("mailto:me@example.org".into()))
    );
    assert_eq!(
        LinkAction::parse("../other%20file.md#part", document),
        Some(LinkAction::Local(PathBuf::from("/docs/other file.md")))
    );
    assert_eq!(
        LinkAction::parse("./sub/./page.md", document),
        Some(LinkAction::Local(PathBuf::from("/docs/guide/sub/page.md")))
    );
    for refused in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "/etc/passwd",
        "\\\\server\\share",
    ] {
        assert_eq!(LinkAction::parse(refused, document), None, "{refused}");
    }
    assert_eq!(LinkAction::parse("other.md", ""), None);
}

#[test]
fn heading_slugs_follow_github() {
    assert_eq!(slug("Été 2.0: les *nouveautés*!"), "été-20-les-nouveautés");
    assert_eq!(slug("  API_v2 - Guide "), "api_v2---guide");
}
