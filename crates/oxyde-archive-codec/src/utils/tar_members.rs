//! TAR headers taken as members, shared by listing, decoding, opening and
//! extraction so every path sees the same entries as `tar_fidelity`.
use oxyde_archive_protocol::utils::{archive_io_protocol::Special, archive_links::target_text};
use std::io::{self, Read};

/// Skips PAX global headers (`g`): they describe the archive, not a member
/// (`git archive` writes the commit there, so GitHub source archives start
/// with one). Members are numbered after this filter.
pub fn members<'a, R: Read>(
    entries: tar::Entries<'a, R>,
) -> impl Iterator<Item = io::Result<tar::Entry<'a, R>>> {
    entries.filter(|entry| {
        !entry
            .as_ref()
            .is_ok_and(|entry| entry.header().entry_type().is_pax_global_extensions())
    })
}

/// `Some(true)` for a directory, `Some(false)` for a file, `None` for links
/// and special files. Contiguous (`7`) and GNU sparse (`S`) members are
/// files: the tar crate expands sparse holes and reports the real size.
/// PAX sparse members (`GNU.sparse.*`) are refused, since the crate would
/// return their sparse map as content under a `GNUSparseFile.N` name.
pub fn directory<R: Read>(entry: &mut tar::Entry<'_, R>) -> io::Result<Option<bool>> {
    let kind = entry.header().entry_type();
    if let Some(extensions) = entry.pax_extensions()? {
        // The crate splits records on newlines, so a binary attribute value
        // reads as malformed records, which it ignores everywhere else too.
        for extension in extensions.flatten() {
            if extension.key_bytes().starts_with(b"GNU.sparse.") {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "PAX sparse TAR members are not supported",
                ));
            }
        }
    }
    Ok(if kind.is_dir() {
        Some(true)
    } else if kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse() {
        Some(false)
    } else {
        None
    })
}

/// What a TAR member is, with the target of a link.
#[derive(Debug, PartialEq, Eq)]
pub enum Member {
    Directory,
    File,
    Special(Special, Vec<u8>),
}

/// Hard links may repeat the content they share, which is not read.
pub fn member<R: Read>(entry: &mut tar::Entry<'_, R>) -> io::Result<Member> {
    if let Some(directory) = directory(entry)? {
        return Ok(if directory {
            Member::Directory
        } else {
            Member::File
        });
    }
    let kind = entry.header().entry_type();
    let link = if kind.is_symlink() {
        Special::SymbolicLink
    } else if kind.is_hard_link() {
        Special::HardLink
    } else if kind.is_fifo() || kind.is_character_special() || kind.is_block_special() {
        return Ok(Member::Special(Special::Device, Vec::new()));
    } else {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "This type of TAR member is not supported",
        ));
    };
    let target = entry.link_name_bytes().unwrap_or_default();
    Ok(match target_text(&target) {
        Some(target) => Member::Special(link, target.as_bytes().to_vec()),
        None => Member::Special(Special::UnreadableLink, Vec::new()),
    })
}
