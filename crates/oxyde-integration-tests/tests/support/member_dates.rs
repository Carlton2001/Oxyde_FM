//! What leaves a downloaded archive keeps the date of its member, under the Internet mark.
use super::{fixtures, native, operation, slot};
use oxyde_archive::commands::archive;
use oxyde_fs::systems::file_ops::{FileOpType, FileOperationManager};
use oxyde_platform_windows::platform::platform;
use std::{
    fs,
    path::Path,
    sync::atomic::Ordering,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const MARK: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

/// The date the fixture in 7z gives its member.
pub(super) fn of_seven_zip() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_234_567_890)
}

fn date(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

fn mark(path: &Path) -> Option<Vec<u8>> {
    platform().read_file_provenance(path).unwrap()
}

#[test]
fn every_way_out_of_a_marked_archive_keeps_the_date_of_the_member() {
    let _slot = slot();
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        archive::with_archive_cache_base_for_tests(&base, || {
            for (index, (source, name, _)) in fixtures(temp.path()).into_iter().enumerate() {
                let extract = |target: &str, turbo: bool| {
                    let target = temp.path().join(format!("{target}-{index}-{turbo}"));
                    let op = operation(FileOpType::Extract);
                    op.lock()
                        .unwrap()
                        .turbo_flag
                        .store(turbo, Ordering::Relaxed);
                    FileOperationManager::perform_extract(
                        &op,
                        vec![source.clone()],
                        Some(target.clone()),
                    )
                    .unwrap();
                    target.join(name)
                };
                let plain = extract("plain", false);
                assert_eq!(mark(&plain), None);
                let expected = date(&plain);
                let dated = expected < SystemTime::now() - Duration::from_secs(86_400);
                assert!(dated, "{source:?}");

                platform().write_file_provenance(&source, MARK).unwrap();
                let member = source.join(name);
                let exported = temp.path().join(format!("exported-{index}"));
                let pasted = temp.path().join(format!("pasted-{index}"));
                fs::create_dir(&exported).unwrap();
                fs::create_dir(&pasted).unwrap();
                FileOperationManager::perform_copy(
                    &operation(FileOpType::Copy),
                    vec![member.clone()],
                    Some(pasted.clone()),
                    false,
                    None,
                )
                .unwrap();
                for (way, path) in [
                    ("extracted", extract("marked", false)),
                    ("extracted with Turbo", extract("marked", true)),
                    (
                        "opened",
                        archive::prepare_archive_file_for_open(&member).unwrap(),
                    ),
                    (
                        "exported",
                        archive::extract_archive_file_to(&member, &exported)
                            .unwrap()
                            .path,
                    ),
                    ("pasted", pasted.join(member.file_name().unwrap())),
                ] {
                    let source = source.file_name().unwrap();
                    assert_eq!(date(&path), expected, "{source:?} {way}");
                    assert_eq!(mark(&path).as_deref(), Some(MARK), "{source:?} {way}");
                }
            }
        });
    });
}
