use super::{spaced_byte_index, spaced_display_index, SPACE_MARK};

#[test]
fn spaces_shown_as_dots_keep_carets_on_the_original_characters() {
    for content in ["", "abc", " ‹Counter›", "a  b ", "été 密 🔑"] {
        let shown = content.replace(' ', SPACE_MARK.encode_utf8(&mut [0; 4]));
        let mut boundaries = content
            .char_indices()
            .map(|(byte, _)| byte)
            .collect::<Vec<_>>();
        boundaries.push(content.len());
        for byte in boundaries {
            let display = spaced_display_index(content, byte);
            assert!(shown.is_char_boundary(display));
            assert_eq!(&shown[display..], shown_from(content, byte));
            assert_eq!(spaced_byte_index(content, display), byte);
        }
        assert_eq!(spaced_byte_index(content, shown.len() + 4), content.len());
    }
}

/// What follows `byte` in the shown text, built apart.
fn shown_from(content: &str, byte: usize) -> String {
    content[byte..].replace(' ', SPACE_MARK.encode_utf8(&mut [0; 4]))
}

#[test]
fn a_dot_inside_the_line_lands_on_its_space() {
    // `a·b`: the dot takes bytes 1..3 of the line shown.
    assert_eq!(spaced_byte_index("a b", 2), 2);
    assert_eq!(spaced_byte_index("a b", 3), 2);
}
