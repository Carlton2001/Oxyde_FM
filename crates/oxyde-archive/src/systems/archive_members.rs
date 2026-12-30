//! What a view cannot show of the archive it was decoded from, kept for its rebuild: the links,
//! each held by a small file in its place, and the permissions, dates and shared content of
//! every member.
use crate::models::error::{ArchiveLinkIssue, ArchiveLinkRefusal, MemberLeft};
use crate::platform::{platform, LinkTarget};
use crate::systems::file_ops::archives::{ArchiveViewLinks, Leaving};
use crate::utils::archive_io_protocol::{Extras, Special, Timestamp};
use crate::utils::archive_links::{
    confined_target, reparse_target, reparse_text, target_text, WSL,
};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A link as an archive stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldLink {
    pub kind: Special,
    pub data: Vec<u8>,
    /// Whether it leads to a folder: Windows creates another kind of link then.
    pub directory: bool,
}

impl HeldLink {
    fn text(&self) -> Option<String> {
        match self.kind {
            Special::HardLink => None,
            Special::WindowsLink => reparse_target(&self.data),
            _ => target_text(&self.data).map(str::to_owned),
        }
    }
}

/// The links the views of one operation hold. The file in the place of each is one no archive
/// and no user could have made: it bears random bytes that never leave this process.
#[derive(Debug)]
pub(crate) struct HeldLinks {
    token: [u8; TOKEN],
    links: Mutex<Vec<Arc<HeldLink>>>,
}

const TOKEN: usize = 32;
const SIZE: usize = TOKEN + 8;

impl Default for HeldLinks {
    fn default() -> Self {
        let mut token = [0; TOKEN];
        for half in token.chunks_mut(16) {
            half.copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        }
        Self {
            token,
            links: Mutex::default(),
        }
    }
}

impl HeldLinks {
    /// The content of the file that stands for `link` in a view.
    pub fn hold(&self, link: HeldLink) -> [u8; SIZE] {
        let mut links = self.links.lock().unwrap();
        let mut content = [0; SIZE];
        content[..TOKEN].copy_from_slice(&self.token);
        content[TOKEN..].copy_from_slice(&(links.len() as u64).to_le_bytes());
        links.push(Arc::new(link));
        content
    }

    /// The link that `file` stands for, if any.
    pub fn find(&self, mut file: &File) -> io::Result<Option<Arc<HeldLink>>> {
        if file.metadata()?.len() != SIZE as u64 {
            return Ok(None);
        }
        let mut content = [0; SIZE];
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut content)?;
        file.seek(SeekFrom::Start(0))?;
        if content[..TOKEN] != self.token {
            return Ok(None);
        }
        let place = u64::from_le_bytes(content[TOKEN..].try_into().map_err(io::Error::other)?);
        let links = self.links.lock().unwrap();
        let link = usize::try_from(place).ok().and_then(|at| links.get(at));
        // One that nothing tells must not go into an archive as a file.
        link.cloned()
            .map(Some)
            .ok_or_else(|| io::Error::other("Archive link lost"))
    }
}

impl HeldLinks {
    /// Where `path` is in the view `root`: the links to folders that hold it are followed, as a
    /// system does, and with `through` the one it names too. None leads out of the view.
    pub fn follow(&self, root: &Path, path: &Path, through: bool) -> io::Result<PathBuf> {
        const HOPS: usize = 40;
        if self.links.lock().unwrap().is_empty() {
            return Ok(root.join(path));
        }
        let broken = || io::Error::other(ArchiveLinkIssue::Broken);
        let mut left: Vec<_> = path.iter().rev().map(ToOwned::to_owned).collect();
        let mut place = PathBuf::new();
        let mut hops = 0;
        while let Some(name) = left.pop() {
            if name == ".." {
                place.pop();
                continue;
            }
            place.push(name);
            if left.is_empty() && !through {
                break;
            }
            let at = root.join(&place);
            let Some(link) = std::fs::symlink_metadata(&at)
                .is_ok_and(|found| found.is_file() && found.len() == self.size())
                .then(|| File::open(&at).and_then(|file| self.find(&file)))
                .transpose()?
                .flatten()
            else {
                continue;
            };
            hops += 1;
            let text = link.text().filter(|_| hops <= HOPS);
            let text = text.and_then(|text| confined_target(&place, &text));
            place.pop();
            let text = text.ok_or_else(broken)?;
            let parts = text.split('/').filter(|part| !matches!(*part, "" | "."));
            left.extend(parts.rev().map(Into::into));
        }
        Ok(root.join(place))
    }
}

/// What the links of `target`, a link of a disk, are to an archive: a text, `/` between names.
/// An error names one that has none: a mounted volume, a command of the Store, a name that is
/// no text.
pub(crate) fn storable(path: &Path, target: &LinkTarget) -> io::Result<Vec<u8>> {
    let refused = || ArchiveLinkRefusal::error(path);
    let text = if cfg!(windows) {
        windows_text(target.data())
    } else {
        target_text(target.data()).map(str::to_owned)
    };
    text.map(String::into_bytes).ok_or_else(refused)
}

/// The target that the data of a Windows link give, as the other systems write it.
pub(crate) fn windows_text(data: &[u8]) -> Option<String> {
    let text = reparse_text(data)?;
    if data.starts_with(&WSL.to_le_bytes()) {
        return Some(text);
    }
    if mounted_volume(data) {
        return None;
    }
    let text = match text.strip_prefix(r"\??\UNC\") {
        // A share: \\server\share.
        Some(share) => format!(r"\\{share}"),
        None => text.strip_prefix(r"\??\").unwrap_or(&text).to_owned(),
    };
    target_text(text.replace('\\', "/").as_bytes()).map(str::to_owned)
}

/// Whether the data of a Windows link lead to a volume, whatever name it shows.
fn mounted_volume(data: &[u8]) -> bool {
    let volume: Vec<u8> = r"\??\Volume{"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    data.windows(volume.len()).any(|part| part == volume)
}

impl ArchiveViewLinks for HeldLinks {
    fn size(&self) -> u64 {
        SIZE as u64
    }

    fn leaving(&self, file: &File, place: &Path) -> io::Result<Option<Leaving>> {
        let Some(link) = self.find(file)? else {
            return Ok(None);
        };
        if link.kind == Special::HardLink {
            return Ok(Some(Leaving::Left(MemberLeft::NoOriginal)));
        }
        let Some(text) = link.text() else {
            return Ok(Some(Leaving::Left(MemberLeft::Unreadable)));
        };
        Ok(Some(match confined_target(place, &text) {
            Some(text) => {
                let target = platform().relative_link(&text, link.directory);
                // The file that stands for it has the date of the member.
                Leaving::Link(target.dated(file.metadata()?.modified().ok()))
            }
            None => Leaving::Left(MemberLeft::Outside),
        }))
    }

    fn entering(
        &self,
        path: &Path,
        target: &LinkTarget,
        returns_to: Option<&Path>,
    ) -> io::Result<Option<Vec<u8>>> {
        let data = storable(path, target)?;
        let returns = |place| {
            let text = target_text(&data);
            text.is_some_and(|text| confined_target(place, text).is_some())
        };
        if !returns_to.is_none_or(returns) {
            return Ok(None);
        }
        let held = self.hold(HeldLink {
            kind: Special::SymbolicLink,
            data,
            directory: target.is_directory(),
        });
        Ok(Some(held.to_vec()))
    }
}

/// What the archive says of a member besides its name and content.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    /// None when the archive tells none.
    pub mode: Option<u32>,
    pub modified: Option<Timestamp>,
    pub created: Option<Timestamp>,
    pub accessed: Option<Timestamp>,
    /// The members that are one file under several names, in a TAR.
    pub group: Option<u64>,
    /// What Oxyde does not use, for a rebuild.
    pub extras: Option<Arc<Extras>>,
}

/// Those of a view, by path from its root. What changes the view tells it here: a path without
/// record is a new item.
#[derive(Debug, Default)]
pub(crate) struct Records {
    by_path: HashMap<PathBuf, Kept>,
    groups: u64,
    /// That of the archive, a ZIP.
    comment: Vec<u8>,
}

impl Records {
    pub fn new(members: impl Iterator<Item = (PathBuf, Kept)>, comment: Vec<u8>) -> Self {
        Self {
            by_path: members.collect(),
            groups: 0,
            comment,
        }
    }

    pub fn comment(&self) -> &[u8] {
        &self.comment
    }

    pub fn get(&self, path: &Path) -> Option<&Kept> {
        self.by_path.get(path)
    }

    pub fn new_group(&mut self) -> u64 {
        self.groups += 1;
        self.groups
    }

    /// `path` is another name of the file `source`, which alone tells what they are.
    pub fn same_file(&mut self, source: &Path, path: &Path) {
        let Some(mut kept) = self.get(source).cloned() else {
            return;
        };
        kept.group = kept.group.or_else(|| Some(self.new_group()));
        for path in [source, path] {
            self.by_path.insert(path.to_path_buf(), kept.clone());
        }
    }

    /// The item at `path` was replaced, or made: `kept` when it comes from an archive.
    pub fn received(&mut self, path: &Path, kept: Option<Kept>) {
        match kept {
            Some(kept) => self.by_path.insert(path.to_path_buf(), kept),
            None => self.by_path.remove(path),
        };
    }

    /// The item at `source`, with all it holds, is at `destination` now.
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    pub fn renamed(&mut self, source: &Path, destination: &Path) {
        for (path, kept) in std::mem::take(&mut self.by_path) {
            let path = match path.strip_prefix(source) {
                Ok(inner) if inner.as_os_str().is_empty() => destination.to_path_buf(),
                Ok(inner) => destination.join(inner),
                Err(_) => path,
            };
            self.by_path.insert(path, kept);
        }
    }
}

#[cfg(test)]
#[path = "archive_members/tests/held.rs"]
mod tests;
