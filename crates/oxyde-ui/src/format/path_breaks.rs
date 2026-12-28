//! Where a long Windows path goes to the next line. A text only breaks it after the colon of
//! its drive, or in the middle of a name.
use gpui::SharedString;

/// No break beside it.
const JOINED: char = '\u{2060}';
/// A break is possible here.
const BREAK: char = '\u{200b}';

/// `text` to show on several lines: its paths break after their separators, and keep their
/// first folder beside the drive. Never for a text that can be copied: the marks go with it.
pub(crate) fn breakable_paths(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    if !text.contains('\\') {
        return text;
    }
    let mut marked = String::with_capacity(text.len() + 32);
    let mut characters = text.chars().peekable();
    let mut before = [None; 2];
    while let Some(character) = characters.next() {
        let drive =
            matches!(before, [Some(letter), Some(':')] if char::is_ascii_alphabetic(&letter));
        if character != '\\' {
            marked.push(character);
        } else if drive {
            marked.push(JOINED);
            marked.push(character);
        } else {
            marked.push(character);
            // Two of them start the path of a share.
            let share = before[1] == Some('\\') || characters.peek() == Some(&'\\');
            if !share && characters.peek().is_some() {
                marked.push(BREAK);
            }
        }
        before = [before[1], Some(character)];
    }
    marked.into()
}

#[cfg(test)]
#[path = "tests/path_breaks.rs"]
mod tests;
