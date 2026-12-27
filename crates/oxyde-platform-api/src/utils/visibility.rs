pub use oxyde_core::utils::visibility::is_visible;
/// Attributes of the entries of one directory, including the names its own list hides.
pub struct DirectoryAttributes {
    listed: std::collections::HashSet<String>,
}

impl DirectoryAttributes {
    pub fn load(directory: &std::path::Path) -> Self {
        Self {
            listed: crate::platform::platform().listed_hidden_names(directory),
        }
    }

    /// Hidden, system and reparse point flags, as `get_file_attributes` returns them.
    pub fn of(&self, metadata: &std::fs::Metadata, name: &str) -> (bool, bool, bool) {
        self.with_listed(super::get_file_attributes(metadata, name), name)
    }

    /// The same flags without the entry's metadata, where the system needs only its name.
    pub fn of_name(&self, name: &str) -> Option<(bool, bool, bool)> {
        let attributes = crate::platform::platform().file_attributes_from_name(name)?;
        Some(self.with_listed(attributes, name))
    }

    fn with_listed(
        &self,
        (hidden, system, reparse): (bool, bool, bool),
        name: &str,
    ) -> (bool, bool, bool) {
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
pub struct WalkAttributes {
    directories: std::collections::HashMap<std::path::PathBuf, DirectoryAttributes>,
}

impl WalkAttributes {
    pub fn of(
        &mut self,
        path: &std::path::Path,
        metadata: &std::fs::Metadata,
        name: &str,
    ) -> (bool, bool, bool) {
        self.around(path).of(metadata, name)
    }

    /// Those of the directory holding `path`.
    pub fn around(&mut self, path: &std::path::Path) -> &DirectoryAttributes {
        let parent = path.parent().unwrap_or(path);
        if !self.directories.contains_key(parent) {
            // A walk goes folder by folder: forgetting old ones only costs a reload.
            if self.directories.len() >= MAX_CACHED_DIRECTORIES {
                self.directories.clear();
            }
            self.directories
                .insert(parent.to_path_buf(), DirectoryAttributes::load(parent));
        }
        &self.directories[parent]
    }
}
