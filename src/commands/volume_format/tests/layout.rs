use super::{slots, DiskPartition, Slot, MIB};

const GIB: u64 = 1024 * MIB;

fn partition(offset: u64, bytes: u64) -> DiskPartition {
    DiskPartition {
        offset,
        bytes,
        ..Default::default()
    }
}

#[test]
fn a_volume_filling_its_disk_leaves_no_free_space() {
    // A mebibyte kept at each end is alignment, not free space.
    let disk = 16 * GIB;
    let partitions = [partition(MIB, disk - 2 * MIB)];
    assert_eq!(
        slots(disk, &partitions),
        vec![Slot::Partition(&partitions[0])]
    );
}

#[test]
fn partitions_come_in_disk_order_with_the_free_space_between() {
    let disk = 16 * GIB;
    let partitions = [partition(8 * GIB, 4 * GIB), partition(MIB, 2 * GIB)];
    assert_eq!(
        slots(disk, &partitions),
        vec![
            Slot::Partition(&partitions[1]),
            Slot::Free(6 * GIB - MIB),
            Slot::Partition(&partitions[0]),
            Slot::Free(4 * GIB),
        ]
    );
}

#[test]
fn an_image_written_stick_shows_its_unused_room() {
    let disk = 16 * GIB;
    let partitions = [partition(0, 4 * GIB), partition(4 * GIB, 4 * MIB)];
    let drawn = slots(disk, &partitions);
    assert_eq!(drawn.len(), 3);
    assert_eq!(drawn[2], Slot::Free(12 * GIB - 4 * MIB));
}

#[test]
fn empty_entries_are_left_out() {
    let disk = 16 * GIB;
    let partitions = [partition(MIB, disk - 2 * MIB), partition(0, 0)];
    assert_eq!(slots(disk, &partitions).len(), 1);
}
