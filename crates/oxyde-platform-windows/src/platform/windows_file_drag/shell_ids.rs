//! The Shell's identifiers of dragged items (`Shell IDList Array`), as Explorer's drags
//! carry them. Some targets read nothing else: the taskbar pins a program only from them.
use crate::platform::FileDragItems;
use windows::Win32::UI::Shell::ILGetSize;

/// Blocking: the Shell parses each path, which may reach a network server. `None` when
/// one cannot be named, the drag then offering its paths alone.
pub(in crate::platform) fn read(paths: &[String]) -> FileDragItems {
    FileDragItems(lists(paths).and_then(|lists| array(&lists)))
}

fn lists(paths: &[String]) -> Option<Vec<Vec<u8>>> {
    let _apartment = super::super::windows_com::ComApartment::mta_or_existing().ok()?;
    let lists = super::super::windows_shell_selection::identifiers(paths).ok()?;
    let bytes = lists.iter().map(|list| {
        let list = list.pointer();
        // SAFETY: a list of the Shell, alive meanwhile, as long as it says.
        unsafe {
            let size = ILGetSize(Some(list)) as usize;
            std::slice::from_raw_parts(list.cast::<u8>(), size).to_vec()
        }
    });
    Some(bytes.collect())
}

/// The identifiers of an absolute list, without its terminator. `None` if malformed.
fn split(list: &[u8]) -> Option<Vec<&[u8]>> {
    let mut ids = Vec::new();
    let mut rest = list;
    loop {
        let size = u16::from_le_bytes(rest.get(..2)?.try_into().ok()?) as usize;
        if size == 0 {
            return Some(ids);
        }
        if size < 2 {
            return None;
        }
        ids.push(rest.get(..size)?);
        rest = &rest[size..];
    }
}

/// A `CIDA` of absolute `lists`. Items of one folder are that folder and their last
/// identifiers, as Explorer gives them; items of several folders are full lists under the
/// desktop, the empty list.
pub(super) fn array(lists: &[Vec<u8>]) -> Option<Vec<u8>> {
    let split = lists
        .iter()
        .map(|list| split(list).filter(|ids| !ids.is_empty()))
        .collect::<Option<Vec<_>>>()?;
    let parent = |ids: &[&[u8]]| ids[..ids.len() - 1].concat();
    let shared = split
        .first()
        .map(|first| parent(first))
        .filter(|folder| split.iter().all(|ids| parent(ids) == *folder));
    let (folder, items): (Vec<u8>, Vec<Vec<u8>>) = match shared {
        Some(folder) => (
            folder,
            split
                .iter()
                .map(|ids| ids[ids.len() - 1].to_vec())
                .collect(),
        ),
        None => (Vec::new(), split.iter().map(|ids| ids.concat()).collect()),
    };
    let header = 4 * (items.len() + 2);
    let mut offsets = Vec::with_capacity(items.len() + 1);
    let mut offset = header;
    for list in std::iter::once(&folder).chain(&items) {
        offsets.push(u32::try_from(offset).ok()?);
        offset += list.len() + 2;
    }
    let mut bytes = Vec::with_capacity(offset);
    bytes.extend(u32::try_from(items.len()).ok()?.to_le_bytes());
    for offset in offsets {
        bytes.extend(offset.to_le_bytes());
    }
    for list in std::iter::once(&folder).chain(&items) {
        bytes.extend(list);
        bytes.extend([0, 0]);
    }
    Some(bytes)
}

#[cfg(test)]
#[path = "tests/shell_ids.rs"]
mod tests;
