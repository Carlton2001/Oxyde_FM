//! What a volume lies on. UDisks2 gives no drive to an unlocked volume, nor to an LVM or RAID
//! one: the first shares the drive of its encrypted block, which is locked and ejected with
//! it; the others only tell their disks, since releasing those takes more than unmounting.
use super::udisks::Block;

/// Fills `drive` and `disks_below`. `disks` gives the numbers of the whole disks under a
/// device.
pub(super) fn resolve(blocks: &mut [Block], disks: impl Fn(u64) -> Vec<u64>) {
    for index in 0..blocks.len() {
        if blocks[index].drive.is_some() {
            continue;
        }
        let drive = encrypted_block(&blocks[index], blocks).and_then(|block| block.drive.clone());
        if drive.is_some() {
            blocks[index].drive = drive;
        } else {
            blocks[index].disks_below = known_disks(&blocks[index], blocks, &disks);
        }
    }
}

/// The locked form of an unlocked volume.
pub(super) fn encrypted_block<'a>(block: &Block, blocks: &'a [Block]) -> Option<&'a Block> {
    let object = block.unlocked_from.as_ref()?;
    blocks.iter().find(|other| &other.object == object)
}

/// Whether an encrypted block has no unlocked volume.
pub(super) fn is_locked(block: &Block, blocks: &[Block]) -> bool {
    block.encrypted
        && !blocks
            .iter()
            .any(|other| other.unlocked_from.as_ref() == Some(&block.object))
}

fn known_disks(block: &Block, blocks: &[Block], disks: &impl Fn(u64) -> Vec<u64>) -> Vec<String> {
    // Only what the drive list may show: UDisks2 also lists swap and empty loop devices.
    if block.loop_backing.is_some() || !(block.encrypted || block.mount_points.is_some()) {
        return Vec::new();
    }
    let known: Option<Vec<String>> = disks(block.number)
        .into_iter()
        .map(|number| {
            blocks
                .iter()
                .find(|other| other.number == number && other.drive.is_some())
                .map(|disk| disk.object.clone())
        })
        .collect();
    known.unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/layers.rs"]
mod tests;
