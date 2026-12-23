//! Tells when the folders held for a requested path are exactly those of its resolved path,
//! from their handles alone: no text of the requested path is compared.
use super::windows_archive_source::identity;
use super::windows_final_path::{final_name, is_volume_root};
use oxyde_platform_api::systems::kept_handles::KeptFile;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, Prefix};
use std::sync::Arc;
use windows::Win32::Storage::FileSystem::VOLUME_NAME_NT;

const SEPARATOR: u16 = b'\\' as u16;

/// Held without delete sharing, such folders can be neither renamed nor replaced.
pub(super) fn are_fixed(held: &[Arc<KeptFile>], directory: &File, resolved: &Path) -> bool {
    // A server alone decides where a name leads and whether a sharing mode counts.
    !super::hardware::is_network_path(resolved)
        && matches!(same_folders(held, directory, resolved), Ok(true))
}

fn same_folders(held: &[Arc<KeptFile>], directory: &File, resolved: &Path) -> io::Result<bool> {
    let mut components = resolved.components();
    let drive = matches!(
        components.next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_))
    );
    if !drive || components.next() != Some(Component::RootDir) {
        return Ok(false);
    }
    let names: Vec<_> = components.map(|name| name.as_os_str()).collect();
    // A SUBST drive starts below the root, and a folder that could not be held is missing.
    let depth = names.len() + 1;
    if held.len() != 2 * depth {
        return Ok(false);
    }
    let object = identity(directory)?;
    if object.is_path() {
        return Ok(false);
    }
    let target = native_name(directory)?;
    for folders in held.chunks(depth) {
        if !is_volume_root(&folders[0])? || identity(&folders[depth - 1])? != object {
            return Ok(false);
        }
        // The native name of a handle carries its device, and a held link keeps its own
        // name: what lies past a link, a mount or another volume no longer follows.
        let mut expected = native_name(&folders[0])?;
        for (folder, name) in folders[1..].iter().zip(&names) {
            if expected.last() != Some(&SEPARATOR) {
                expected.push(SEPARATOR);
            }
            expected.extend(name.encode_wide());
            if native_name(folder)? != expected {
                return Ok(false);
            }
        }
        if expected != target {
            return Ok(false);
        }
    }
    Ok(true)
}

fn native_name(file: &File) -> io::Result<Vec<u16>> {
    Ok(final_name(file, VOLUME_NAME_NT)?.encode_wide().collect())
}

#[cfg(test)]
#[path = "windows_held_names/tests/folders.rs"]
mod tests;
