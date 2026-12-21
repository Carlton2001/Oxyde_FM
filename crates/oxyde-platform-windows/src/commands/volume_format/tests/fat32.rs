use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

struct Image(Vec<u8>);

impl Sectors for Image {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> std::io::Result<()> {
        assert_eq!(offset % 512, 0, "unaligned write");
        assert_eq!(data.len() % 512, 0, "partial sector");
        let start = offset as usize;
        self.0[start..start + data.len()].copy_from_slice(data);
        Ok(())
    }
}

struct Quiet(AtomicBool);

impl FormatProgress for Quiet {
    fn report(&self, _: FormatStage, _: u64, _: u64) {}
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

fn u16_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from(u32::from_le_bytes(
        bytes[offset..offset + 4].try_into().unwrap(),
    ))
}

#[test]
fn layouts_align_data_on_the_disk() {
    for (volume, cluster) in [(128 * GIB, 32768), (40 * GIB, 32768), (64 * MIB, 512)] {
        let layout = Layout::new(volume, 512, cluster, MIB).unwrap();
        let data = MIB + layout.data_offset();
        assert_eq!(data % MIB, 0, "{volume} {cluster}");
        // A reader counts the clusters from the boot record alone.
        let data_sectors = u64::from(layout.total_sectors)
            - u64::from(layout.reserved_sectors)
            - 2 * u64::from(layout.fat_sectors);
        let clusters = data_sectors / u64::from(layout.sectors_per_cluster);
        assert_eq!(clusters, u64::from(layout.clusters));
        assert!((65_525..0x0FFF_FFF5).contains(&clusters));
        assert!((clusters + 2) * 4 <= u64::from(layout.fat_sectors) * 512);
    }
}

#[test]
fn sizes_fat32_cannot_hold_are_refused() {
    // Too few clusters.
    assert_eq!(
        Layout::new(64 * MIB, 512, 4096, MIB),
        Err(FormatFailure::Size)
    );
    // More than 2^32 sectors.
    assert_eq!(
        Layout::new(4096 * GIB, 512, 32768, MIB),
        Err(FormatFailure::Size)
    );
}

#[test]
fn a_written_volume_reads_back() {
    let volume = 64 * MIB;
    let layout = Layout::new(volume, 512, 512, MIB).unwrap();
    let mut image = Image(vec![0xAB; volume as usize]);
    let label = *b"OXYDE      ";
    let progress = Quiet(AtomicBool::new(false));
    write(&mut image, &layout, &label, 0x1234_5678, false, &progress).unwrap();
    let bytes = &image.0;
    assert_eq!(&bytes[0..3], &[0xEB, 0x58, 0x90]);
    assert_eq!(u16_at(bytes, 11), 512);
    assert_eq!(bytes[13], 1);
    assert_eq!(u16_at(bytes, 14), u64::from(layout.reserved_sectors));
    assert_eq!(bytes[16], 2);
    assert_eq!(u32_at(bytes, 28), 2048);
    assert_eq!(u32_at(bytes, 32), volume / 512);
    assert_eq!(u32_at(bytes, 44), 2);
    assert_eq!(u32_at(bytes, 67), 0x1234_5678);
    assert_eq!(&bytes[71..82], b"OXYDE      ");
    assert_eq!(&bytes[82..90], b"FAT32   ");
    assert_eq!(&bytes[510..512], &[0x55, 0xAA]);
    // The backup boot record is the same.
    assert_eq!(&bytes[0..512 * 3], &bytes[512 * 6..512 * 9]);
    // FSInfo counts the clusters free besides the root folder's.
    assert_eq!(u32_at(bytes, 512), 0x4161_5252);
    assert_eq!(u32_at(bytes, 512 + 488), u64::from(layout.clusters) - 1);
    // Both FATs mark the media and the root folder's chain end, then nothing.
    for copy in 0..2 {
        let fat = layout.fat_offset(copy) as usize;
        assert_eq!(u32_at(bytes, fat), 0x0FFF_FFF8);
        assert_eq!(u32_at(bytes, fat + 4), 0x0FFF_FFFF);
        assert_eq!(u32_at(bytes, fat + 8), 0x0FFF_FFFF);
        assert!(bytes[fat + 12..fat + layout.fat_sectors as usize * 512]
            .iter()
            .all(|byte| *byte == 0));
    }
    // The root folder holds the volume name, then nothing.
    let root = layout.data_offset() as usize;
    assert_eq!(&bytes[root..root + 11], b"OXYDE      ");
    assert_eq!(bytes[root + 11], 0x08);
    assert!(bytes[root + 32..root + 512].iter().all(|byte| *byte == 0));
    // A quick format leaves the data past the root folder as it was.
    assert_eq!(bytes[root + 512], 0xAB);
}

#[test]
fn a_full_format_zeroes_the_data() {
    let volume = 64 * MIB;
    let layout = Layout::new(volume, 512, 512, MIB).unwrap();
    let mut image = Image(vec![0xAB; volume as usize]);
    let progress = Quiet(AtomicBool::new(false));
    write(&mut image, &layout, b"           ", 1, true, &progress).unwrap();
    let root = layout.data_offset() as usize;
    // No name: the root folder is empty.
    assert!(image.0[root..].iter().all(|byte| *byte == 0));
}

#[test]
fn a_cancelled_format_writes_no_boot_record() {
    let layout = Layout::new(64 * MIB, 512, 512, MIB).unwrap();
    let mut image = Image(vec![0xAB; 64 * MIB as usize]);
    let progress = Quiet(AtomicBool::new(true));
    assert_eq!(
        write(&mut image, &layout, b"           ", 1, true, &progress),
        Err(FormatFailure::Cancelled)
    );
    assert_eq!(image.0[510], 0xAB);
}
