//! Raw HTML in Markdown, split into tags, comments and text. Only the
//! elements GitHub renders in READMEs are interpreted, by the parser; nothing
//! is ever executed or fetched, and any other tag stays literal text.

/// A piece of raw HTML, in source order.
#[derive(Debug, PartialEq)]
pub(super) enum Token<'a> {
    Text(&'a str),
    /// `<!-- … -->`, possibly cut by the end of the input.
    Comment,
    Tag(Tag<'a>),
}

#[derive(Debug, PartialEq)]
pub(super) struct Tag<'a> {
    /// The tag as written, shown literally when Oxyde does not interpret it.
    pub(super) raw: &'a str,
    /// Lowercase element name.
    pub(super) name: String,
    pub(super) closing: bool,
    attributes: &'a str,
}

impl Tag<'_> {
    /// The value of attribute `key`, entities decoded; `Some("")` when it has none.
    pub(super) fn attribute(&self, key: &str) -> Option<String> {
        let mut rest = self.attributes;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if rest.is_empty() {
                return None;
            }
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
                .unwrap_or(rest.len());
            let name = &rest[..end];
            rest = rest[end..].trim_start();
            let value = if let Some(after) = rest.strip_prefix('=') {
                let after = after.trim_start();
                let (value, next) = match after.chars().next() {
                    Some(quote @ ('"' | '\'')) => {
                        let body = &after[1..];
                        let close = body.find(quote).unwrap_or(body.len());
                        (&body[..close], &body[(close + 1).min(body.len())..])
                    }
                    _ => {
                        let close = after.find(char::is_whitespace).unwrap_or(after.len());
                        (&after[..close], &after[close..])
                    }
                };
                rest = next;
                value
            } else {
                ""
            };
            if name.eq_ignore_ascii_case(key) {
                return Some(decode_entities(value));
            }
        }
    }
}

/// Splits raw HTML into tokens. A `<` that opens no tag is text.
pub(super) fn tokens(source: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut text = 0;
    let mut index = 0;
    while let Some(found) = source[index..].find('<') {
        let start = index + found;
        let rest = &source[start..];
        let end = if rest.starts_with("<!--") {
            Some(rest.find("-->").map_or(source.len(), |end| start + end + 3))
        } else {
            tag_end(rest).map(|end| start + end)
        };
        let Some(end) = end else {
            index = start + 1;
            continue;
        };
        if text < start {
            tokens.push(Token::Text(&source[text..start]));
        }
        let raw = &source[start..end];
        tokens.push(match parse_tag(raw) {
            Some(tag) => Token::Tag(tag),
            None => Token::Comment,
        });
        text = end;
        index = end;
    }
    if text < source.len() {
        tokens.push(Token::Text(&source[text..]));
    }
    tokens
}

/// The length of the tag `rest` starts with, quotes respected.
fn tag_end(rest: &str) -> Option<usize> {
    let after = rest[1..].strip_prefix('/').unwrap_or(&rest[1..]);
    if !after.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut quote = None;
    for (offset, c) in rest.char_indices().skip(1) {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(offset + 1),
            (None, '<') => return None,
            _ => {}
        }
    }
    None
}

/// `None` for a comment.
fn parse_tag(raw: &str) -> Option<Tag<'_>> {
    if raw.starts_with("<!--") {
        return None;
    }
    let inner = &raw[1..raw.len() - 1];
    let (closing, inner) = match inner.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, inner),
    };
    let end = inner
        .find(|c: char| c.is_whitespace() || c == '/')
        .unwrap_or(inner.len());
    Some(Tag {
        raw,
        name: inner[..end].to_ascii_lowercase(),
        closing,
        attributes: &inner[end..],
    })
}

/// Decodes numeric references and the named entities READMEs use.
pub(super) fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        let tail = &rest[start..];
        // A name ends within 32 bytes: looking further for each `&` would make a
        // long text without `;` quadratic.
        let entity = tail.as_bytes()[1..]
            .iter()
            .take(33)
            .position(|byte| *byte == b';')
            .and_then(|end| Some((entity(&tail[1..=end])?, end + 2)));
        match entity {
            Some((character, length)) => {
                decoded.push(character);
                rest = &tail[length..];
            }
            None => {
                decoded.push('&');
                rest = &tail[1..];
            }
        }
    }
    decoded.push_str(rest);
    decoded
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let value = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(value).filter(|c| *c != '\0');
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "laquo" => '«',
        "raquo" => '»',
        "middot" => '·',
        "bull" => '•',
        "deg" => '°',
        "times" => '×',
        "rarr" => '→',
        "larr" => '←',
        "check" => '✓',
        _ => return None,
    })
}

#[cfg(test)]
#[path = "tests/html.rs"]
mod tests;
