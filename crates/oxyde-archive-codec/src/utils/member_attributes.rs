//! What the attributes ZIP and 7z record make of a member: a Unix mode, or Windows flags.
use oxyde_archive_protocol::utils::{
    archive_io_protocol::{Entry, Special},
    archive_links::{Node, Tree, MAX_REPARSE, MAX_TARGET},
};

const KIND: u32 = 0o170000;
const LINK: u32 = 0o120000;
/// FILE_ATTRIBUTE_REPARSE_POINT: 7-Zip sets it on the links of Windows it stores, whose
/// content is then the data of the link.
const REPARSE: u32 = 0x400;

/// `mode`: the whole Unix mode when the archive gives one, then `attributes` are ignored.
pub fn special(mode: Option<u32>, attributes: u32, directory: bool, size: u64) -> Option<Special> {
    let fits = |largest: usize| (1..=largest as u64).contains(&size);
    let reparse = mode.is_none() && attributes & REPARSE != 0;
    if directory {
        // Of a linked folder, 7-Zip keeps nothing but the folder.
        return reparse.then_some(Special::UnreadableLink);
    }
    match mode.map(|mode| mode & KIND) {
        Some(LINK) if fits(MAX_TARGET) => Some(Special::SymbolicLink),
        Some(LINK) => Some(Special::UnreadableLink),
        Some(0 | 0o100000 | 0o040000) => None,
        Some(_) => Some(Special::Device),
        // Any larger file is one its driver served, whose content the archive holds.
        None => (reparse && fits(MAX_REPARSE)).then_some(Special::WindowsLink),
    }
}

/// OneDrive sets the flag of a link on real folders too: one that holds members of the archive
/// is such a folder. `folder`: whether the archive gives this member as one.
pub fn keep_real_folders(members: &mut [Entry], folder: impl Fn(usize) -> bool) {
    let linked: Vec<usize> = (0..members.len())
        .filter(|index| members[*index].special.is_some() && folder(*index))
        .collect();
    if linked.is_empty() {
        return;
    }
    let names = members.iter().map(|member| member.name.as_str());
    let tree = Tree::new(names.map(|name| (name, Node::Other)));
    for index in linked {
        let member = &mut members[index];
        if tree.is_folder(&member.name) {
            member.directory = true;
            member.special = None;
        }
    }
}

/// The permissions a mode gives, or all those a new item may have. A mode without any is one
/// that its program did not fill.
pub fn permissions(mode: Option<u32>, directory: bool) -> u32 {
    match mode {
        Some(mode) if mode & 0o777 != 0 => mode & 0o7777,
        _ if directory => 0o777,
        _ => 0o666,
    }
}

/// The Unix mode of a 7z member: p7zip and 7-Zip announce it in the attributes of Windows.
pub fn seven_mode(attributes: Option<u32>) -> Option<u32> {
    attributes
        .filter(|attributes| attributes & 0x8000 != 0 || attributes >> 16 & KIND != 0)
        .map(|attributes| attributes >> 16)
}

/// The Unix mode of a ZIP member, None from Windows.
pub fn zip_mode<R: std::io::Read>(file: &zip::read::ZipFile<'_, R>) -> Option<u32> {
    // Info-ZIP, then the tools of macOS.
    matches!(file.system(), zip::System::Unix | zip::System::OsDarwin)
        .then(|| file.unix_mode())
        .flatten()
}

pub fn zip_special<R: std::io::Read>(file: &zip::read::ZipFile<'_, R>) -> Option<Special> {
    // The low half of the attributes is Windows' in every ZIP that has it.
    special(
        zip_mode(file),
        file.external_attributes(),
        file.is_dir(),
        file.size(),
    )
}

#[cfg(test)]
#[path = "member_attributes/tests/kinds.rs"]
mod tests;
