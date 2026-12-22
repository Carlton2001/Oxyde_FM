//! What a click on a rendered link does, and the anchors links point to.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum LinkAction {
    /// A heading, an `<a name>` or a footnote of the document.
    Anchor(String),
    /// Opened by the desktop: a web page or a mail address.
    External(String),
    /// A file or folder beside the document, shown in the pane.
    Local(PathBuf),
}

/// Footnote definitions take an anchor no heading slug can produce.
pub(super) fn footnote_anchor(number: usize) -> String {
    format!("^{number}")
}

impl LinkAction {
    /// `None` for a destination Oxyde does not follow: another scheme, an
    /// absolute path, or any local link without a document folder. A click
    /// only shows a local target in the pane, so `..` is allowed, unlike images.
    pub(super) fn parse(destination: &str, document: &str) -> Option<Self> {
        let destination = destination.trim();
        let decode = |value: &str| {
            percent_encoding::percent_decode_str(value)
                .decode_utf8()
                .ok()
                .map(|value| value.into_owned())
        };
        if let Some(fragment) = destination.strip_prefix('#') {
            return decode(fragment).map(Self::Anchor);
        }
        if destination.chars().any(char::is_control) {
            return None;
        }
        if let Some((scheme, _)) = destination.split_once(':') {
            let web = ["http", "https", "mailto"]
                .iter()
                .any(|allowed| scheme.eq_ignore_ascii_case(allowed));
            return web.then(|| Self::External(destination.to_owned()));
        }
        if destination.starts_with("www.") {
            return Some(Self::External(format!("https://{destination}")));
        }
        if destination.contains('@') && !destination.contains('/') {
            return Some(Self::External(format!("mailto:{destination}")));
        }
        let path = destination.split(['?', '#']).next()?;
        let path = decode(path)?;
        let relative = Path::new(&path);
        if path.is_empty()
            || path.starts_with(['/', '\\'])
            || relative.has_root()
            || relative
                .components()
                .any(|component| matches!(component, std::path::Component::Prefix(_)))
        {
            return None;
        }
        if document.is_empty() {
            return None;
        }
        // Resolved by hand: the pane compares the target with its listing's paths,
        // which hold no `.` or `..`.
        let mut target = Path::new(document).parent()?.to_path_buf();
        for component in relative.components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    target.pop();
                }
                std::path::Component::Normal(part) => target.push(part),
                _ => return None,
            }
        }
        Some(Self::Local(target))
    }
}

/// The anchor GitHub gives a heading: lowercase letters, digits, `-` and `_`,
/// spaces turned into hyphens.
pub(super) fn slug(text: &str) -> String {
    text.trim()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
#[path = "tests/links.rs"]
mod tests;
