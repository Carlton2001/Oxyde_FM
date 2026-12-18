/// Listing and search use the same visibility contract: System takes precedence
/// over Hidden when both attributes are set. Names alone never imply System.
pub(crate) fn is_visible(hidden: bool, system: bool, show_hidden: bool, show_system: bool) -> bool {
    if system {
        show_system
    } else {
        show_hidden || !hidden
    }
}

/// Attributes of the entries of one directory, including the names its own list hides.
pub(crate) struct DirectoryAttributes {
    listed: std::collections::HashSet<String>,
}

impl DirectoryAttributes {
    pub(crate) fn load(directory: &std::path::Path) -> Self {
        Self {
            listed: crate::platform::platform().listed_hidden_names(directory),
        }
    }

    /// Hidden, system and reparse point flags, as `get_file_attributes` returns them.
    pub(crate) fn of(&self, metadata: &std::fs::Metadata, name: &str) -> (bool, bool, bool) {
        let (hidden, system, reparse) = super::get_file_attributes(metadata, name);
        (hidden || self.listed.contains(name), system, reparse)
    }
}

/// The entries of one folder a panel shows, for walks outside the listing.
pub struct ShownEntries {
    attributes: DirectoryAttributes,
    show_hidden: bool,
    show_system: bool,
}

impl ShownEntries {
    pub fn load(directory: &std::path::Path, show_hidden: bool, show_system: bool) -> Self {
        Self {
            attributes: DirectoryAttributes::load(directory),
            show_hidden,
            show_system,
        }
    }

    /// `metadata` is the entry's own, a link not followed.
    pub fn shows(&self, metadata: &std::fs::Metadata, name: &str) -> bool {
        let (hidden, system, _) = self.attributes.of(metadata, name);
        is_visible(hidden, system, self.show_hidden, self.show_system)
    }
}

/// Folders whose attributes one walk keeps, so a huge tree does not grow the cache without end.
const MAX_CACHED_DIRECTORIES: usize = 4096;

/// Loads each directory's list once during a recursive walk.
#[derive(Default)]
pub(crate) struct WalkAttributes {
    directories: std::collections::HashMap<std::path::PathBuf, DirectoryAttributes>,
}

impl WalkAttributes {
    pub(crate) fn of(
        &mut self,
        path: &std::path::Path,
        metadata: &std::fs::Metadata,
        name: &str,
    ) -> (bool, bool, bool) {
        let parent = path.parent().unwrap_or(path);
        if !self.directories.contains_key(parent) {
            // A walk goes folder by folder: forgetting old ones only costs a reload.
            if self.directories.len() >= MAX_CACHED_DIRECTORIES {
                self.directories.clear();
            }
            self.directories
                .insert(parent.to_path_buf(), DirectoryAttributes::load(parent));
        }
        self.directories[parent].of(metadata, name)
    }
}

#[cfg(test)]
#[path = "visibility/tests/attributes.rs"]
mod tests;
