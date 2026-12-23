use super::*;

const MIB: u64 = 1 << 20;

#[test]
fn a_share_or_a_slow_disk_copies_only_many_small_files_together() {
    for storage in [Storage::Network, Storage::Other] {
        assert_eq!(worker_count(0, 0, 8, storage), 1);
        assert_eq!(worker_count(3, 3 * MIB / 2, 8, storage), 1);
        assert_eq!(worker_count(8, 8 * MIB / 2, 8, storage), 4);
        assert_eq!(worker_count(8, 8 * 64 * MIB, 8, storage), 1);
    }
}

#[test]
fn a_slow_disk_never_alternates_between_files_longer_than_a_head_movement() {
    for average in [1, 4, 31] {
        assert_eq!(worker_count(100, 100 * average * MIB, 8, Storage::Other), 1);
        assert_eq!(
            worker_count(100, 100 * average * MIB, 8, Storage::Network),
            4
        );
    }
}

#[test]
fn solid_state_copy_parallelizes_large_and_few_files_within_core_bounds() {
    assert_eq!(worker_count(1, 1 << 30, 8, Storage::Solid), 1);
    assert_eq!(worker_count(2, 2 << 30, 8, Storage::Solid), 4);
    for (cores, workers) in [(1, 2), (2, 2), (4, 4), (32, 4)] {
        assert_eq!(
            worker_count(8, 8 * 64 * MIB, cores, Storage::Solid),
            workers
        );
    }
}

#[test]
fn the_least_fit_storage_decides() {
    assert!(Storage::Solid < Storage::Network && Storage::Network < Storage::Other);
    assert_eq!(storage(std::iter::empty()), Storage::Solid);
}
