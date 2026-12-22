#[test]
#[ignore = "Read-only benchmark of the current user's recycle bin"]
fn benchmark_current_recycle_bin() {
    let started = std::time::Instant::now();
    let entries = crate::platform::platform()
        .list_trash_entries()
        .unwrap()
        .expect("native display listing");
    println!(
        "native_display items={} elapsed={:?}",
        entries.len(),
        started.elapsed()
    );
    let started = std::time::Instant::now();
    let legacy = trash::os_limited::list().expect("Shell property listing");
    println!(
        "shell_properties items={} elapsed={:?}",
        legacy.len(),
        started.elapsed()
    );
    let by_path: std::collections::HashMap<_, _> = entries
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect();
    for item in &legacy {
        let path = item.id.to_string_lossy();
        let entry = by_path.get(path.as_ref()).expect("same Shell identity");
        assert_eq!(
            entry.original_path,
            crate::commands::ops::original_trash_path(item).to_string_lossy()
        );
        assert_eq!(entry.deleted_time / 1000, item.time_deleted.max(0) as u64);
    }
    let mut actual: Vec<_> = entries.iter().map(|entry| entry.path.clone()).collect();
    let mut expected: Vec<_> = legacy
        .iter()
        .map(|entry| entry.id.to_string_lossy().into_owned())
        .collect();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}
