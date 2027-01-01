//! What a rewritten file keeps of the one it replaces, as if it had been written in place.
use super::ExtendedAttributes;
use rustix::io::Errno;
use std::{fs::File, io, os::unix::fs::MetadataExt};

const ACCESS_LIST: &str = "system.posix_acl_access";

pub(super) fn keep(original: &File, rewritten: &File) -> io::Result<()> {
    let wanted = original.metadata()?;
    let mut now = rewritten.metadata()?;
    if (now.uid(), now.gid()) != (wanted.uid(), wanted.gid()) {
        // Only an administrator gives a file away; its owner may give it to one of their groups.
        let group = Some(rustix::fs::Gid::from_raw(wanted.gid()));
        let owner = Some(rustix::fs::Uid::from_raw(wanted.uid()));
        if rustix::fs::fchown(rewritten, owner, group).is_err() {
            let _ = rustix::fs::fchown(rewritten, None, group);
        }
        now = rewritten.metadata()?;
    }
    let mut mode = wanted.mode() & 0o777;
    let attributes = super::linux_extended_attributes::read(original).unwrap_or_else(|error| {
        log::warn!("Extended attributes not kept: {error}");
        // An access list, perhaps: the bits of the group are then not its own.
        mode = without_group(mode);
        ExtendedAttributes::default()
    });
    let (access, others): (Vec<_>, Vec<_>) = attributes
        .0
        .into_iter()
        .partition(|(name, _)| name == ACCESS_LIST);
    let others = ExtendedAttributes(others);
    if let Err(error) = super::linux_extended_attributes::write(rewritten, &others) {
        log::warn!("Rewritten file: {error}");
    }
    let list = access.into_iter().next().map(|(_, list)| list);
    let stranger = (now.gid() != wanted.gid()).then(|| now.gid());
    give_rights(rewritten, list, mode, stranger)
}

/// The bits of `mode`, its group having no more than everybody has.
fn without_group(mode: u32) -> u32 {
    mode & (!0o070 | (mode & 0o007) << 3)
}

/// Gives `rewritten` the access list and the mode of the file it replaces. `stranger` is the
/// group it stays in when it cannot be put in that file's.
fn give_rights(
    rewritten: &File,
    list: Option<Vec<u8>>,
    mut mode: u32,
    stranger: Option<u32>,
) -> io::Result<()> {
    // The one its folder gives to all that is created there.
    match rustix::fs::fremovexattr(rewritten, ACCESS_LIST) {
        Ok(()) | Err(Errno::NODATA | Errno::OPNOTSUPP) => {}
        Err(error) => log::warn!("Access list of the folder left: {error}"),
    }
    let listed = list.is_some();
    let list = list.and_then(|list| match stranger {
        Some(group) => for_group(list, group),
        None => Some(list),
    });
    let given = list.is_some_and(|list| {
        let list = ExtendedAttributes(vec![(ACCESS_LIST.into(), list)]);
        super::linux_extended_attributes::write(rewritten, &list)
            .inspect_err(|error| log::warn!("Rewritten file: {error}"))
            .is_ok()
    });
    // With a list, these bits are its mask, which bounds the accounts it names.
    if !given && (listed || stranger.is_some()) {
        mode = without_group(mode);
    }
    match super::linux_file_copy::set_mode(rewritten, mode) {
        Err(error) if rewritten.metadata()?.mode() & 0o777 & !mode == 0 => {
            log::warn!("Permissions not kept: {error}");
            Ok(())
        }
        result => result,
    }
}

/// The access list `list` for a file of `group` instead of its own: the accounts it names
/// keep theirs, and `group` has no more than it had. None for a list of an unknown form.
fn for_group(mut list: Vec<u8>, group: u32) -> Option<Vec<u8>> {
    const OWNING_GROUP: u16 = 0x04;
    const GROUP: u16 = 0x08;
    const OTHERS: u16 = 0x20;
    // linux/posix_acl_xattr.h: a version, then a tag, permissions and an account each.
    let (version, entries) = list.split_first_chunk::<4>()?;
    if *version != 2_u32.to_le_bytes() || entries.len() % 8 != 0 {
        return None;
    }
    let read = |entry: &[u8; 8]| {
        let short = |at: usize| u16::from_le_bytes([entry[at], entry[at + 1]]);
        let account = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]);
        (short(0), short(2), account)
    };
    let mut bound = None;
    for (tag, permissions, account) in entries.as_chunks::<8>().0.iter().map(read) {
        if tag == OTHERS || (tag == GROUP && account == group) {
            bound = Some(bound.unwrap_or(7) & permissions);
        }
    }
    let bound = bound?;
    for entry in list[4..].as_chunks_mut::<8>().0 {
        let (tag, permissions, _) = read(entry);
        if tag == OWNING_GROUP {
            entry[2..4].copy_from_slice(&(permissions & bound).to_le_bytes());
        }
    }
    Some(list)
}

#[cfg(test)]
#[path = "linux_kept_attributes/tests/keep.rs"]
mod tests;
