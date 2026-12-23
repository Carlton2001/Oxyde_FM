use super::*;
use windows::Win32::Storage::FileSystem::SetFileInformationByHandle;

fn change(path: &Path) -> FileChange {
    changed(&open(path, false).unwrap())
        .unwrap()
        .expect("the temporary folder must lie on a local NTFS or ReFS volume")
}

/// Runs `action` on the file, then gives it back all its dates.
fn under_its_dates(path: &Path, action: impl FnOnce(&File)) {
    const SIZE: u32 = std::mem::size_of::<FILE_BASIC_INFO>() as u32;
    let file = File::options().read(true).write(true).open(path).unwrap();
    let handle = HANDLE(file.as_raw_handle());
    let mut dates = FILE_BASIC_INFO::default();
    unsafe {
        GetFileInformationByHandleEx(handle, FileBasicInfo, (&raw mut dates).cast(), SIZE).unwrap();
        action(&file);
        SetFileInformationByHandle(handle, FileBasicInfo, (&raw const dates).cast(), SIZE).unwrap();
    }
}

#[test]
fn a_write_moves_the_change_time_even_with_its_date_set_back() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("source.zip");
    std::fs::write(&path, b"content").unwrap();
    let date = || std::fs::metadata(&path).unwrap().modified().unwrap();
    let (written, before) = (date(), change(&path));
    assert!(before.time.elapsed().unwrap() < Duration::from_secs(60));
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(&path, b"CONTENT").unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(written)
        .unwrap();
    assert_eq!(date(), written);
    assert!(change(&path).time > before.time);
}

#[test]
fn a_write_shows_even_with_the_change_time_set_back() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("source.zip");
    std::fs::write(&path, b"content").unwrap();
    let before = change(&path);
    assert!(change(&path) == before, "reading is no change");
    under_its_dates(&path, |file| {
        file.seek_write(b"CONTENT", 0).unwrap();
    });
    let after = change(&path);
    assert_eq!(after.time, before.time);
    assert!(after.proof != before.proof);
}

/// A volume without a journal, or a file it has not recorded: the content answers.
#[test]
fn without_a_journal_both_ends_of_the_content_tell_a_change() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("source.zip");
    for size in [0u64, 1, 64 * 1024, 100_000, 128 * 1024, 200_000] {
        std::fs::write(&path, vec![b'a'; size as usize]).unwrap();
        for journal in [None, Some(0)] {
            let proof = || change_proof(journal, &open(&path, false).unwrap()).unwrap();
            let before = proof();
            assert!(matches!(before, ChangeProof::Ends(_)));
            for at in [Some(0), size.checked_sub(1)].into_iter().flatten() {
                if at < size {
                    under_its_dates(&path, |file| {
                        file.seek_write(b"b", at).unwrap();
                    });
                    assert!(proof() != before, "{size} {at}");
                    under_its_dates(&path, |file| {
                        file.seek_write(b"a", at).unwrap();
                    });
                }
            }
            assert!(proof() == before, "{size}");
        }
    }
    let file = open(&path, false).unwrap();
    assert!(change_proof(Some(7), &file).unwrap() == ChangeProof::Journal(7));
}
