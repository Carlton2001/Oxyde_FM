use std::io::{self, Read};
use std::path::Path;

const MAX_TEXT_BYTES: u64 = 64 * 1024;
const MAX_TEXT_CHARACTERS: usize = 4096;
const MAX_TEXT_LINES: usize = 15;

pub fn read_text_preview(path: &Path) -> io::Result<String> {
    text_preview(oxyde_core::utils::open_regular::open_regular(path)?)
}

fn text_preview(reader: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    reader.take(MAX_TEXT_BYTES).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    // The intermediate snippet is bounded by the read budget. Keep the existing
    // lines() behavior for CRLF and a final newline, then bound display length.
    let snippet = text
        .lines()
        .take(MAX_TEXT_LINES)
        .collect::<Vec<_>>()
        .join("\n");
    // No font draws a control character: the text system would try every installed one, for
    // 40 ms on the interface's thread.
    let shown = |character: char| match character {
        '\n' | '\t' => character,
        _ if character.is_control() => ' ',
        _ => character,
    };
    Ok(snippet
        .chars()
        .take(MAX_TEXT_CHARACTERS)
        .map(shown)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_single_line_and_an_unbounded_reader_remain_bounded() {
        let preview = text_preview(io::repeat(b'a')).unwrap();
        assert_eq!(preview.len(), MAX_TEXT_CHARACTERS);
        let mut input = io::Cursor::new(vec![b'a'; MAX_TEXT_BYTES as usize + 1]);
        text_preview(&mut input).unwrap();
        assert_eq!(input.position(), MAX_TEXT_BYTES);
    }

    #[test]
    fn lines_unicode_and_short_files_are_preserved() {
        assert_eq!(text_preview("école\n🦀".as_bytes()).unwrap(), "école\n🦀");
        assert_eq!(
            text_preview(b"first\r\nsecond\r\n".as_slice()).unwrap(),
            "first\nsecond"
        );
        let input = "line\n".repeat(30);
        assert_eq!(
            text_preview(input.as_bytes()).unwrap().lines().count(),
            MAX_TEXT_LINES
        );
        let mut input = vec![b'a'; MAX_TEXT_BYTES as usize - 1];
        input.extend_from_slice("🦀".as_bytes());
        assert!(text_preview(input.as_slice()).is_ok());
    }

    #[test]
    fn control_characters_show_as_spaces() {
        assert_eq!(
            text_preview(b"a\0b\tc\x1b[1md\re\n\0".as_slice()).unwrap(),
            "a b\tc [1md e\n "
        );
    }
}
