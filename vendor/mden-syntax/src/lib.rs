//! Syntax highlighting by category, shared by MDen and Oxyde.
//!
//! Finds the grammar of a path or a code block language in Syntect's pack, then
//! in bat's through two-face, compiles each grammar on first use and frees it
//! once idle. Text is coloured by [`Kind`], which each application maps to its
//! theme on every frame, so that switching themes never requires another parse.
//! The crate makes no system call: the application handles its [`Event`]s.
use std::ops::Range;

mod analysis;
mod grammars;
mod session;

pub use analysis::{Embeds, analyse, highlight};
pub use grammars::{Event, Grammar, grammar, observe};
pub use session::{Session, State};

/// Larger texts stay plain.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
/// Colouring stops before a longer line: a partial parse cannot preserve context.
pub const MAX_LINE_BYTES: usize = 16 * 1024;
/// Spans of one text at most.
pub const MAX_SPANS: usize = 1_000_000;

/// The category of a span.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Comment = 1,
    String,
    /// Numbers and other constants.
    Constant,
    Keyword,
    /// Names of types, functions and other entities.
    Name,
    Invalid,
    Variable,
    /// Markdown headings, list bullets and quote markers.
    Heading,
    Bold,
    Italic,
}

impl Kind {
    const ALL: [Self; 10] = [
        Self::Comment,
        Self::String,
        Self::Constant,
        Self::Keyword,
        Self::Name,
        Self::Invalid,
        Self::Variable,
        Self::Heading,
        Self::Bold,
        Self::Italic,
    ];

    fn from_category(value: u8) -> Option<Self> {
        Self::ALL.get(usize::from(value).checked_sub(1)?).copied()
    }
}

/// A coloured byte range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: Kind,
}

#[cfg(test)]
mod tests;
