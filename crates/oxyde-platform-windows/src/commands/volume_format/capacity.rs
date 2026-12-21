//! The real capacity of a medium, checked before formatting it: counterfeit sticks claim
//! more than their memory holds, and lose or wrap around what is written past it. Signed
//! blocks are written across the whole volume, then read back. A block found where
//! another was written tells the period at which the medium wraps around; otherwise the
//! first block lost is where it really ends. Formatting erases everything anyway, so
//! nothing is saved first.
use super::fat32::Sectors;
use super::{FormatFailure, FormatProgress, FormatStage};

/// Each block, large enough that the positions written exceed the cache of a stick's
/// controller, which could otherwise answer from memory.
pub const BLOCK: u64 = 64 * 1024;
/// At least this many positions evenly spread, then the powers of two. A cheap stick
/// takes over a second to write each new place, whatever its size: their count makes
/// the check's length.
pub const POSITIONS: u64 = 24;
/// The smallest power of two tested.
const SMALLEST: u64 = 1024 * 1024;
const MAGIC: &[u8; 8] = b"OXYDECAP";

/// A medium read back as well as written.
pub trait Medium: Sectors {
    fn read_at(&mut self, offset: u64, data: &mut [u8]) -> std::io::Result<()>;
}

/// The offsets tested on a volume of `volume_bytes`: multiples of a power of two, the
/// powers of two themselves, and the last block. A medium wrapping its addresses around
/// at a power of two then writes the blocks past its end over others tested, whose
/// distances give the period, smaller than the step included.
pub fn positions(volume_bytes: u64) -> Vec<u64> {
    if volume_bytes < BLOCK {
        return Vec::new();
    }
    let step = (volume_bytes / POSITIONS).max(BLOCK);
    let step = 1u64 << (63 - step.leading_zeros());
    let last = (volume_bytes - BLOCK) / BLOCK * BLOCK;
    let mut positions: Vec<u64> = (0..=last / step).map(|index| index * step).collect();
    positions.extend(
        (SMALLEST.trailing_zeros()..64)
            .map(|shift| 1u64 << shift)
            .take_while(|power| *power <= last),
    );
    positions.push(last);
    positions.sort_unstable();
    positions.dedup();
    positions
}

/// What a block at `offset` holds: its position and the session's nonce, then a
/// sequence drawn from both, so a block moved, zeroed or stale never matches.
pub fn pattern(offset: u64, nonce: u64, block: &mut [u8]) {
    let mut state = (offset ^ nonce.rotate_left(17)) | 1;
    for chunk in block.chunks_mut(8) {
        // xorshift64
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bytes = state.to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    block[..8].copy_from_slice(MAGIC);
    block[8..16].copy_from_slice(&nonce.to_le_bytes());
    block[16..24].copy_from_slice(&offset.to_le_bytes());
}

/// Checks that the volume keeps what is written over its whole size. Fails with
/// `Capacity` giving where it stops keeping it.
pub fn verify(
    medium: &mut dyn Medium,
    volume_bytes: u64,
    nonce: u64,
    progress: &dyn FormatProgress,
) -> Result<(), FormatFailure> {
    let positions = positions(volume_bytes);
    let steps = 2 * positions.len() as u64;
    let mut block = vec![0u8; BLOCK as usize];
    let mut written = Vec::with_capacity(positions.len());
    for (index, offset) in positions.iter().enumerate() {
        if progress.cancelled() {
            return Err(FormatFailure::Cancelled);
        }
        pattern(*offset, nonce, &mut block);
        // A refused write is a block the medium does not have.
        written.push(medium.write_at(*offset, &block).is_ok());
        progress.report(FormatStage::Verifying, index as u64 + 1, steps);
    }
    let mut expected = vec![0u8; BLOCK as usize];
    let mut first_lost = None;
    // Blocks found where others were written: the medium wraps around every `period`.
    let mut period = 0u64;
    for (index, offset) in positions.iter().enumerate() {
        if progress.cancelled() {
            return Err(FormatFailure::Cancelled);
        }
        pattern(*offset, nonce, &mut expected);
        let read = written[index] && medium.read_at(*offset, &mut block).is_ok();
        if !read || block != expected {
            first_lost.get_or_insert(*offset);
            if let Some(moved) = read.then(|| written_at(&block, nonce)).flatten() {
                if moved > *offset {
                    period = gcd(period, moved - *offset);
                }
            }
        }
        progress.report(
            FormatStage::Verifying,
            (positions.len() + index) as u64 + 1,
            steps,
        );
    }
    let Some(lost) = first_lost else {
        return Ok(());
    };
    let usable = if period > 0 {
        period.min(volume_bytes)
    } else {
        lost
    };
    log::warn!(
        "The medium keeps {usable} of its {volume_bytes} bytes (first block lost at {lost}, \
         wrapping every {period})"
    );
    Err(FormatFailure::Capacity {
        usable,
        total: volume_bytes,
    })
}

/// Where a block read back was written, if it is one of this session's.
fn written_at(block: &[u8], nonce: u64) -> Option<u64> {
    let mut expected = vec![0u8; block.len()];
    let offset = u64::from_le_bytes(block[16..24].try_into().ok()?);
    (block[..8] == MAGIC[..] && block[8..16] == nonce.to_le_bytes()).then_some(())?;
    // The whole block, not only its header, must be that one's.
    pattern(offset, nonce, &mut expected);
    (block == expected.as_slice()).then_some(offset)
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A nonce of this session, from the time and the address space.
pub fn nonce() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let local = 0u8;
    (now.as_nanos() as u64) ^ ((&local as *const u8 as u64).rotate_left(32))
}

#[cfg(test)]
#[path = "tests/capacity.rs"]
mod tests;
