//! The text of the filter field, a pattern once it holds `*` or `?`, as in quick search.
use super::Roots;
use oxyde_platform_api::models::FileEntry;
use oxyde_search::commands::search::wildcards;

pub(crate) struct Text {
    text: String,
    pattern: Option<glob::Pattern>,
}

impl Text {
    pub(crate) fn new(text: &str) -> Self {
        let text = text.trim().to_lowercase();
        let pattern = text
            .contains(['*', '?'])
            .then(|| wildcards(&text).ok())
            .flatten();
        Self { text, pattern }
    }

    /// Whether the name of `file`, or its path from the search's start, holds the text.
    pub(crate) fn matches(&self, file: &FileEntry, roots: &Roots) -> bool {
        if self.text.is_empty() {
            return true;
        }
        let path = roots.relative(&file.path).to_lowercase();
        match &self.pattern {
            Some(pattern) => pattern.matches(&file.name.to_lowercase()) || pattern.matches(&path),
            None => path.contains(&self.text) || file.name.to_lowercase().contains(&self.text),
        }
    }
}
