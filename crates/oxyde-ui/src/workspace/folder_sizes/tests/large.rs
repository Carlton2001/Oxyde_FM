//! Large folders let the smaller ones have their first size before them.
use super::*;

fn sizes(paths: &[&str], now: Instant) -> FolderSizes {
    let mut sizes = FolderSizes::default();
    for path in paths {
        sizes.enqueue_at((*path).into(), now);
    }
    sizes
}

fn size(value: u64) -> FolderSizeResult {
    FolderSizeResult {
        size: value,
        files_count: 1,
        folders_count: 0,
    }
}

fn names(batch: &[(String, u64)]) -> Vec<&str> {
    batch.iter().map(|(path, _)| path.as_str()).collect()
}

/// Runs the queue to its end, one job finishing at a time, the oldest short one first:
/// `large` folders outlast a short measurement. Returns the order of the results.
fn order(sizes: &mut FolderSizes, large: &[&str], now: Instant) -> Vec<String> {
    let mut running: VecDeque<(String, u64)> = VecDeque::new();
    let mut done = Vec::new();
    loop {
        running.extend(sizes.take_available_at(2, now));
        assert!(running.len() <= 2);
        let short = running
            .iter()
            .position(|(path, _)| sizes.limit(path).is_some());
        let Some((path, revision)) = running.remove(short.unwrap_or(0)) else {
            assert!(!sizes.has_pending());
            return done;
        };
        if sizes.limit(&path).is_some() && large.contains(&path.as_str()) {
            sizes.postpone(&path, revision);
        } else {
            sizes.complete_at(path.clone(), revision, size(1), now);
            done.push(path);
        }
    }
}

#[test]
fn small_folders_have_their_size_before_the_large_ones_listed_first() {
    let now = Instant::now() + Duration::from_secs(1);
    let mut sizes = sizes(&["big 1", "big 2", "a", "b", "c"], now);
    assert_eq!(
        order(&mut sizes, &["big 1", "big 2"], now),
        ["a", "b", "c", "big 1", "big 2"]
    );
}

#[test]
fn one_large_folder_advances_while_the_others_are_tried() {
    let now = Instant::now() + Duration::from_secs(1);
    let mut sizes = sizes(&["1", "2", "3", "4"], now);
    let first = sizes.take_available_at(2, now);
    assert_eq!(names(&first), ["1", "2"]);
    assert_eq!(sizes.limit("1"), Some(SHORT_LIMIT));
    sizes.postpone("1", first[0].1);
    let next = sizes.take_available_at(2, now);
    assert_eq!(names(&next), ["1"]);
    assert_eq!(sizes.limit("1"), None);
    // The other slot is left to the short measurements as long as there are some.
    sizes.postpone("2", first[1].1);
    let third = sizes.take_available_at(2, now);
    assert_eq!(names(&third), ["3"]);
    sizes.postpone("3", third[0].1);
    let fourth = sizes.take_available_at(2, now);
    assert_eq!(names(&fourth), ["4"]);
    sizes.complete_at("4".into(), fourth[0].1, size(1), now);
    assert_eq!(names(&sizes.take_available_at(2, now)), ["2"]);
    assert!(sizes.take_available_at(2, now).is_empty());
}

#[test]
fn a_change_during_the_short_measurement_adds_no_second_pass() {
    let now = Instant::now() + Duration::from_secs(1);
    let mut sizes = sizes(&["big"], now);
    let first = sizes.take_available_at(1, now);
    sizes.enqueue_at("big".into(), now);
    assert!(sizes.provisional_paths().contains("big"));
    sizes.postpone("big", first[0].1);
    assert!(sizes.provisional_paths().is_empty());
    // Nor does one while it waits.
    sizes.enqueue_at("big".into(), now);
    assert_eq!(order(&mut sizes, &["big"], now), ["big"]);
    assert!(sizes.queue.is_empty() && sizes.postponed.is_empty());
}

#[test]
fn a_large_folder_measured_once_is_measured_again_without_a_limit() {
    let now = Instant::now() + Duration::from_secs(1);
    let mut sizes = sizes(&["big"], now);
    assert_eq!(order(&mut sizes, &["big"], now), ["big"]);
    let ready: Vec<_> = sizes
        .ready_batch()
        .into_iter()
        .map(|(path, revision, _)| (path, revision))
        .collect();
    sizes.published(&ready);
    sizes.enqueue_at("big".into(), now);
    let later = now + RESCAN_INTERVAL;
    assert_eq!(names(&sizes.take_available_at(1, later)), ["big"]);
    assert_eq!(sizes.limit("big"), None);
}

fn tab(names: &[&str]) -> TabState {
    let mut tab = TabState::new("tab".into(), "C:/root".into());
    tab.files = names
        .iter()
        .map(|name| FileEntry {
            name: (*name).into(),
            path: format!("C:/root/{name}"),
            is_dir: true,
            ..Default::default()
        })
        .collect::<Vec<_>>()
        .into();
    tab.show_size_histogram = true;
    tab.queue_missing_folder_sizes();
    tab
}

#[test]
fn a_postponed_folder_that_vanishes_is_forgotten() {
    let mut tab = tab(&["big", "small"]);
    let batch = tab.folder_sizes.take_available(2);
    tab.folder_sizes.postpone(&batch[0].0, batch[0].1);
    let remaining: Vec<_> = tab.files.iter().skip(1).cloned().collect();
    tab.files = remaining.into();
    tab.queue_missing_folder_sizes();
    assert!(!tab.folder_sizes.has_pending());
    assert!(tab.folder_sizes.postponed.is_empty());
    // Gone during its short measurement, it is not queued either.
    tab.files = Default::default();
    tab.queue_missing_folder_sizes();
    tab.folder_sizes.postpone(&batch[1].0, batch[1].1);
    assert!(!tab.folder_sizes.has_pending());
}

#[test]
fn leaving_a_folder_keeps_the_button_but_none_of_its_measurements() {
    let mut tab = tab(&["big", "small", "other"]);
    let old = tab.folder_sizes.take_available(2);
    tab.folder_sizes.postpone(&old[0].0, old[0].1);
    let generation = tab.folder_sizes.generation;
    tab.leave_folder_sizes();
    assert!(tab.shows_folder_sizes());
    assert!(!tab.folder_sizes.has_pending() && tab.folder_sizes.postponed.is_empty());
    assert!(!tab.folder_sizes.current(generation, &old[1].0, old[1].1));
    // Hidden in the trash, it is back in the next folder.
    tab.path = "trash://".into();
    assert!(!tab.shows_folder_sizes());
    tab.queue_missing_folder_sizes();
    assert!(!tab.folder_sizes.has_pending());
    tab.path = "C:/root".into();
    tab.queue_missing_folder_sizes();
    assert!(tab.folder_sizes.has_pending());
    tab.reset_folder_sizes();
    assert!(!tab.show_size_histogram);
}
