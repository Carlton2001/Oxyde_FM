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
    let mut same_group = now.gid() == wanted.gid();
    let attributes = super::linux_extended_attributes::read(original).unwrap_or_else(|error| {
        log::warn!("Extended attributes not kept: {error}");
        // An access list, perhaps: the bits of the group are then not its own.
        same_group = false;
        ExtendedAttributes::default()
    });
    let (access, others): (Vec<_>, Vec<_>) = attributes
        .0
        .into_iter()
        .partition(|(name, _)| name == ACCESS_LIST);
    let write = |attributes| {
        super::linux_extended_attributes::write(rewritten, &ExtendedAttributes(attributes))
    };
    if let Err(error) = write(others) {
        log::warn!("Rewritten file: {error}");
    }
    // The one its folder gives to all that is created there.
    match rustix::fs::fremovexattr(rewritten, ACCESS_LIST) {
        Ok(()) | Err(Errno::NODATA | Errno::OPNOTSUPP) => {}
        Err(error) => log::warn!("Access list of the folder left: {error}"),
    }
    if same_group && !access.is_empty() {
        if let Err(error) = write(access) {
            log::warn!("Rewritten file: {error}");
            same_group = false;
        }
    }
    let mut mode = wanted.mode() & 0o777;
    if !same_group {
        // No more than what everybody has.
        mode &= !0o070 | (mode & 0o007) << 3;
    }
    match super::linux_file_copy::set_mode(rewritten, mode) {
        Err(error) if rewritten.metadata()?.mode() & 0o777 & !mode == 0 => {
            log::warn!("Permissions not kept: {error}");
            Ok(())
        }
        result => result,
    }
}

#[cfg(test)]
#[path = "linux_kept_attributes/tests/keep.rs"]
mod tests;
