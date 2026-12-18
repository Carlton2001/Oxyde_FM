use super::super::fat32::Sectors;
use super::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

const GIB: u64 = 1 << 30;

struct Quiet(AtomicBool);

impl FormatProgress for Quiet {
    fn report(&self, _: FormatStage, _: u64, _: u64) {}
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

enum Fault {
    None,
    /// Addresses wrap around past the real size.
    Wraps,
    /// Writes past it are dropped and reads give zeros.
    Drops,
    /// Reads past it fail.
    Fails,
}

/// A medium of `real` bytes claiming more, keeping only the blocks written.
struct Fake {
    real: u64,
    fault: Fault,
    blocks: HashMap<u64, Vec<u8>>,
}

impl Fake {
    fn new(real: u64, fault: Fault) -> Self {
        Self {
            real,
            fault,
            blocks: HashMap::new(),
        }
    }

    fn place(&self, offset: u64) -> Option<u64> {
        match self.fault {
            _ if offset < self.real => Some(offset),
            Fault::None => Some(offset),
            Fault::Wraps => Some(offset % self.real),
            Fault::Drops | Fault::Fails => None,
        }
    }
}

impl Sectors for Fake {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> std::io::Result<()> {
        if let Some(place) = self.place(offset) {
            self.blocks.insert(place, data.to_vec());
        }
        Ok(())
    }
}

impl Medium for Fake {
    fn read_at(&mut self, offset: u64, data: &mut [u8]) -> std::io::Result<()> {
        match self.place(offset) {
            Some(place) => match self.blocks.get(&place) {
                Some(block) => data.copy_from_slice(block),
                None => data.fill(0),
            },
            None if matches!(self.fault, Fault::Fails) => {
                return Err(std::io::ErrorKind::Other.into())
            }
            None => data.fill(0),
        }
        Ok(())
    }
}

fn check(fake: &mut Fake, total: u64) -> Result<(), FormatFailure> {
    verify(fake, total, 0x5EED, &Quiet(AtomicBool::new(false)))
}

#[test]
fn positions_cover_the_volume_on_a_power_of_two_step() {
    let total = 15_501_099_008;
    let tested = positions(total);
    assert_eq!(tested[0], 0);
    let step = 1 << 29;
    assert!((1..total / step).all(|index| tested.contains(&(index * step))));
    assert!((20..34).all(|shift| tested.contains(&(1 << shift))));
    assert!(tested.len() as u64 <= 2 * POSITIONS + 20);
    assert_eq!(*tested.last().unwrap(), (total - BLOCK) / BLOCK * BLOCK);
    assert!(tested.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(positions(BLOCK), vec![0]);
    assert!(positions(BLOCK - 1).is_empty());
}

#[test]
fn a_genuine_medium_passes() {
    let mut fake = Fake::new(64 * GIB, Fault::None);
    assert_eq!(check(&mut fake, 64 * GIB), Ok(()));
}

#[test]
fn a_medium_wrapping_around_shows_its_real_size() {
    let mut fake = Fake::new(8 * GIB, Fault::Wraps);
    assert_eq!(
        check(&mut fake, 64 * GIB),
        Err(FormatFailure::Capacity {
            usable: 8 * GIB,
            total: 64 * GIB
        })
    );
}

#[test]
fn a_medium_wrapping_around_below_the_step_shows_its_real_size() {
    let mut fake = Fake::new(8 * GIB, Fault::Wraps);
    assert_eq!(
        check(&mut fake, 2048 * GIB),
        Err(FormatFailure::Capacity {
            usable: 8 * GIB,
            total: 2048 * GIB
        })
    );
}

#[test]
fn a_medium_dropping_writes_ends_where_it_loses_them() {
    for fault in [Fault::Drops, Fault::Fails] {
        let mut fake = Fake::new(8 * GIB, fault);
        let Err(FormatFailure::Capacity { usable, total }) = check(&mut fake, 64 * GIB) else {
            panic!("a lost block is found");
        };
        assert_eq!(total, 64 * GIB);
        assert!((8 * GIB..8 * GIB + (64 * GIB) / POSITIONS).contains(&usable));
    }
}

#[test]
fn a_cancelled_check_stops() {
    let mut fake = Fake::new(GIB, Fault::None);
    let cancelled = Quiet(AtomicBool::new(true));
    assert_eq!(
        verify(&mut fake, GIB, 1, &cancelled),
        Err(FormatFailure::Cancelled)
    );
}
