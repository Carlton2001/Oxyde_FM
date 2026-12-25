use super::unix_milliseconds;

#[test]
fn a_date_of_the_device_reads_in_local_time() {
    // 1 July 2026 at 12:00 UTC, at most 14 hours from any local noon.
    const NOON: u64 = 1_782_907_200_000;
    let read = unix_milliseconds(46_204.5).unwrap();
    assert!(read.abs_diff(NOON) <= 14 * 3_600_000);
    assert_eq!((read - NOON % 60_000) % 60_000, 0);
    assert_eq!(
        unix_milliseconds(46_204.5 + 1.0 / 86_400.0),
        Some(read + 1_000)
    );
}

#[test]
fn a_missing_or_absurd_date_is_no_date() {
    for date in [0.0, -200_000.0, f64::NAN, f64::INFINITY, 1e12] {
        assert_eq!(unix_milliseconds(date), None, "{date}");
    }
}
