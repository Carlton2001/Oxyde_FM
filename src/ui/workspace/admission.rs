//! Which files a file chooser's request lets its list show: folders always appear, to
//! browse; files do unless folders are chosen, those of the type filter shown, as GTK's
//! filters match them. A tab of a chooser window holds it beside its column filters.
use crate::ui::platform::{FileTypeFilter, FileTypePattern};
use oxyde_platform_api::models::FileEntry;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Admission {
    pub(crate) folders_only: bool,
    pub(crate) types: Option<FileTypeFilter>,
    /// The files' MIME types by path, read when a filter names MIME types.
    pub(crate) content_types: Arc<HashMap<String, &'static str>>,
}

/// Whether a filter needs the files' MIME types.
pub(crate) fn names_mime_types(filter: &FileTypeFilter) -> bool {
    filter
        .patterns
        .iter()
        .any(|pattern| matches!(pattern, FileTypePattern::MimeType(_)))
}

impl Admission {
    /// The admission ready to test entries, its patterns compiled once. `mime_matches`
    /// tells whether a MIME type answers a filter's, as the system's database relates them.
    pub(crate) fn matcher<'a>(
        &'a self,
        mime_matches: &'a dyn Fn(&str, &str) -> bool,
    ) -> Matcher<'a> {
        Matcher {
            admission: self,
            types: self.types.as_ref().map(Types::of),
            mime_matches,
        }
    }
}

pub(crate) struct Matcher<'a> {
    admission: &'a Admission,
    types: Option<Types<'a>>,
    mime_matches: &'a dyn Fn(&str, &str) -> bool,
}

impl Matcher<'_> {
    pub(crate) fn admits(&self, entry: &FileEntry) -> bool {
        entry.is_dir
            || (!self.admission.folders_only
                && self
                    .types
                    .as_ref()
                    .is_none_or(|types| types.admit(entry, self.admission, self.mime_matches)))
    }
}

/// The system's relation between MIME types, which the platform knows.
pub(crate) fn system_mime_matches(mime: &str, pattern: &str) -> bool {
    crate::ui::platform::platform().content_type_matches(mime, pattern)
}

/// A type filter ready to test names: GTK's shell patterns keep case, those of Windows
/// do not, and a filter without rules lets no file through.
struct Types<'a> {
    globs: Vec<glob::Pattern>,
    mime_types: Vec<&'a str>,
}

impl<'a> Types<'a> {
    fn of(filter: &'a FileTypeFilter) -> Self {
        let mut types = Types {
            globs: Vec::new(),
            mime_types: Vec::new(),
        };
        for pattern in &filter.patterns {
            match pattern {
                FileTypePattern::Glob(glob) => types.globs.extend(glob::Pattern::new(glob).ok()),
                FileTypePattern::MimeType(mime) => types.mime_types.push(mime),
            }
        }
        types
    }

    fn admit(
        &self,
        entry: &FileEntry,
        admission: &Admission,
        mime_matches: &dyn Fn(&str, &str) -> bool,
    ) -> bool {
        let options = glob::MatchOptions {
            case_sensitive: !cfg!(target_os = "windows"),
            ..Default::default()
        };
        self.globs
            .iter()
            .any(|glob| glob.matches_with(&entry.name, options))
            || admission
                .content_types
                .get(&entry.path)
                .is_some_and(|mime| {
                    self.mime_types
                        .iter()
                        .any(|pattern| mime_matches(mime, pattern))
                })
    }
}

#[cfg(test)]
#[path = "admission/tests/admission.rs"]
mod tests;
