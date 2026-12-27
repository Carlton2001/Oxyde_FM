//! What a duplicate search walks under the folders it was given.
use crate::utils::visibility::{is_visible, DirectoryAttributes};
use std::cell::LazyCell;
use std::ffi::OsStr;
use std::fs::Metadata;
use std::path::Path;

/// The entries Oxyde's listings show, which the search follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub hidden: bool,
    pub system: bool,
}

impl Shown {
    fn everything(self) -> bool {
        self.hidden && self.system
    }

    fn admits(self, (hidden, system, _): (bool, bool, bool)) -> bool {
        is_visible(hidden, system, self.hidden, self.system)
    }
}

/// Which folders and files a search passes over. A folder it was given is always walked.
#[derive(Clone, Copy)]
pub(super) struct Scope {
    pub(super) shown: Shown,
    /// Tells the system's and the applications' folders, when they are left out.
    pub(super) managed: Option<fn(&Path) -> bool>,
}

impl Scope {
    /// Whether the walk goes on inside `folder`, an entry of another one.
    pub(super) fn enters(self, folder: &Path) -> bool {
        !is_recycle_bin(folder) && !self.managed.is_some_and(|managed| managed(folder))
    }

    /// Whether the listings show an entry of the folder `attributes` describe, which are not
    /// loaded when everything is shown.
    pub(super) fn shows(
        self,
        attributes: &LazyCell<DirectoryAttributes, impl FnOnce() -> DirectoryAttributes>,
        metadata: &Metadata,
        name: &str,
    ) -> bool {
        self.shown.everything() || self.shown.admits(attributes.of(metadata, name))
    }

    /// Whether walking `outer` reaches `inner`, a folder in it: no folder passed over lies
    /// between them.
    pub(super) fn reaches(self, outer: &Path, inner: &Path) -> bool {
        inner
            .ancestors()
            .take_while(|folder| *folder != outer)
            .all(|folder| {
                if self.managed.is_some_and(|managed| managed(folder)) {
                    return false;
                }
                if self.shown.everything() {
                    return true;
                }
                let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
                    return true;
                };
                std::fs::symlink_metadata(folder).map_or(true, |metadata| {
                    self.shown.admits(
                        DirectoryAttributes::load(parent).of(&metadata, &name.to_string_lossy()),
                    )
                })
            })
    }
}

/// The trash of a volume: Windows' own, or the one the desktops of Linux keep at its root.
fn is_recycle_bin_name(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name.eq_ignore_ascii_case("$Recycle.Bin")
        || name == ".Trash"
        || name.strip_prefix(".Trash-").is_some_and(|user| {
            !user.is_empty() && user.bytes().all(|digit| digit.is_ascii_digit())
        })
}

fn is_recycle_bin(folder: &Path) -> bool {
    folder.file_name().is_some_and(is_recycle_bin_name) || folder.ends_with(".local/share/Trash")
}

pub(super) fn is_inside_recycle_bin(path: &Path) -> bool {
    path.ancestors().any(is_recycle_bin)
}
