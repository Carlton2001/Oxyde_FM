use super::*;

#[test]
fn a_write_moves_the_change_time_even_with_its_date_set_back() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("source.zip");
    std::fs::write(&path, b"content").unwrap();
    let read = || {
        let file = open(&path, false).unwrap();
        (
            file.metadata().unwrap().modified().unwrap(),
            changed(&file).unwrap(),
        )
    };
    let (date, before) = read();
    // The temporary folder may lie on a volume without change times.
    let Some(before) = before else { return };
    assert!(before.elapsed().unwrap() < Duration::from_secs(60));
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(&path, b"CONTENT").unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(date)
        .unwrap();
    let (same, after) = read();
    assert_eq!(same, date);
    assert!(after.unwrap() > before);
}
