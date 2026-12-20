use std::ffi::{OsStr, OsString};

/// Cached rules of a retained directory; normalization itself performs no I/O.
#[derive(Clone, Copy)]
pub struct FileNameRules {
    normalize: fn(&OsStr) -> OsString,
}

impl FileNameRules {
    pub fn new(normalize: fn(&OsStr) -> OsString) -> Self {
        Self { normalize }
    }

    pub fn sensitive() -> Self {
        Self {
            normalize: OsStr::to_os_string,
        }
    }

    pub fn key(self, name: &OsStr) -> OsString {
        (self.normalize)(name)
    }
}
