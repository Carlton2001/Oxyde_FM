//! Which decoded files wait for their device: those the user keeps, never a view's.
use super::{fixtures, native, operation};
use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperationManager};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

/// The files `run` settled, each with whether its device was waited for. It must have
/// decoded an archive.
fn settled(run: impl FnOnce()) -> Vec<(bool, PathBuf)> {
    let files = Arc::new(Mutex::new(Vec::new()));
    let observed = files.clone();
    let decoded = Arc::new(AtomicBool::new(false));
    let read = decoded.clone();
    with_hook_for_tests(
        move |stage, file, root| {
            if stage == Stage::BrokerBeforeSourceRead {
                read.store(true, Ordering::Relaxed);
            }
            if matches!(stage, Stage::OutputDurable | Stage::OutputWrittenBack) {
                assert!(file.starts_with(root) && file.is_file());
                let durable = stage == Stage::OutputDurable;
                observed.lock().unwrap().push((durable, file.to_path_buf()));
            }
            Ok(())
        },
        run,
    );
    assert!(decoded.load(Ordering::Relaxed), "no archive was decoded");
    let files = files.lock().unwrap().clone();
    files
}

#[track_caller]
fn assert_all(files: &[(bool, PathBuf)], durable: bool) {
    assert!(!files.is_empty());
    assert!(
        files.iter().all(|(waited, _)| *waited == durable),
        "{files:?}"
    );
}

pub fn only_files_the_user_keeps_wait_for_their_device() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path().join("cache");
        fs::create_dir(&cache).unwrap();
        let added = temp.path().join("added.txt");
        fs::write(&added, b"added").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for (index, (archive, name, bytes)) in fixtures(temp.path()).into_iter().enumerate() {
            let member = archive.join(name);
            let leaf = member.file_name().unwrap().to_owned();
            let folder = |kind: &str| {
                let path = temp.path().join(format!("{kind}-{index}"));
                fs::create_dir(&path).unwrap();
                path
            };

            let extracted = temp.path().join(format!("extracted-{index}"));
            let files = settled(|| {
                FileOperationManager::perform_extract(
                    &operation(FileOpType::Extract),
                    vec![archive.clone()],
                    Some(extracted.clone()),
                )
                .unwrap()
            });
            assert_all(&files, true);
            assert_eq!(fs::read(extracted.join(name)).unwrap(), bytes);

            let exported = folder("exported");
            let files = settled(|| {
                oxyde_archive::commands::archive::with_archive_cache_base_for_tests(&cache, || {
                    oxyde_archive::commands::archive::prepare_archive_file_for_open(&member)
                        .unwrap();
                    oxyde_archive::commands::archive::extract_archive_file_to(&member, &exported)
                        .unwrap();
                })
            });
            assert_all(&files, true);

            // The copy itself is flushed by the file engine, as any other.
            let copied = folder("copied");
            let files = settled(|| {
                FileOperationManager::perform_copy(
                    &operation(FileOpType::Copy),
                    vec![member.clone()],
                    Some(copied.clone()),
                    false,
                    None,
                )
                .unwrap()
            });
            assert_all(&files, false);
            assert_eq!(fs::read(copied.join(&leaf)).unwrap(), bytes);

            // A conflict check reads names, sizes and dates, never the bytes. A folder to
            // merge is compared in a view.
            let merged = folder("merged");
            let source = member.parent().unwrap();
            let taken = merged.join(source.file_name().unwrap());
            fs::create_dir(&taken).unwrap();
            fs::write(taken.join(&leaf), b"here").unwrap();
            let files = settled(|| {
                let conflicts = runtime
                    .block_on(oxyde_fs::commands::ops::check_conflicts(
                        vec![source.to_string_lossy().into_owned()],
                        merged.to_string_lossy().into_owned(),
                    ))
                    .unwrap();
                assert_eq!(conflicts.len(), 2);
            });
            assert!(files.is_empty(), "{files:?}");

            let extension = archive.extension().unwrap();
            if extension != "zip" && extension != "7z" {
                continue;
            }
            let files = settled(|| {
                FileOperationManager::perform_copy(
                    &operation(FileOpType::Copy),
                    vec![added.clone()],
                    Some(archive.clone()),
                    false,
                    None,
                )
                .unwrap();
                oxyde_archive::commands::archive::create_archive_directory_with_quality(
                    &archive.join("created"),
                    "fast",
                )
                .unwrap();
                runtime
                    .block_on(oxyde_archive::commands::io::rename_item_controlled(
                        member.to_string_lossy().into_owned(),
                        member.with_file_name("renamed").to_string_lossy().into(),
                        "fast".into(),
                        Arc::new(AtomicBool::new(false)),
                    ))
                    .unwrap();
                FileOperationManager::perform_delete(
                    &operation(FileOpType::Delete),
                    vec![archive.join("added.txt")],
                )
                .unwrap();
            });
            assert_all(&files, false);
            let rebuilt = temp.path().join(format!("rebuilt-{index}"));
            FileOperationManager::perform_extract(
                &operation(FileOpType::Extract),
                vec![archive],
                Some(rebuilt.clone()),
            )
            .unwrap();
            assert_eq!(fs::read(rebuilt.join("docs/renamed")).unwrap(), bytes);
            assert!(rebuilt.join("created").is_dir() && !rebuilt.join("added.txt").exists());
        }
    });
}
