//! Links that programs or file systems give in an unusual way, and those made to be slow.
use super::*;
use oxyde_core::models::file_entry::ArchiveMember;
use std::sync::{atomic::AtomicUsize, Arc};

/// Gives a member of a ZIP the attributes Windows gives, as 7-Zip records them there.
fn set_windows_attributes(zip: &Path, name: &str, attributes: u32) {
    let mut bytes = fs::read(zip).unwrap();
    let at = (0..bytes.len() - 46)
        .find(|at| {
            bytes[*at..].starts_with(b"PK\x01\x02")
                && bytes[at + 46..].starts_with(name.as_bytes())
                && usize::from(bytes[at + 28]) == name.len()
        })
        .unwrap();
    bytes[at + 5] = 0;
    bytes[at + 38..at + 42].copy_from_slice(&attributes.to_le_bytes());
    fs::write(zip, bytes).unwrap();
}

/// Files, then folders, a name that ends with `/`, each with its attributes.
fn write_with_attributes(path: &Path, members: &[(&str, u32, &[u8])]) {
    if path.extension().is_some_and(|it| it == "zip") {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, _, data) in members {
            if name.ends_with('/') {
                zip.add_directory(*name, options).unwrap();
            } else {
                zip.start_file(*name, options).unwrap();
                zip.write_all(data).unwrap();
            }
        }
        zip.finish().unwrap();
        for (name, attributes, _) in members {
            set_windows_attributes(path, name, *attributes);
        }
        return;
    }
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter};
    let mut writer = ArchiveWriter::create(path).unwrap();
    for (name, attributes, data) in members {
        let folder = name.strip_suffix('/');
        let mut entry = match folder {
            Some(name) => ArchiveEntry::new_directory(name),
            None => ArchiveEntry::new_file(name),
        };
        entry.has_windows_attributes = true;
        entry.windows_attributes = *attributes;
        let data = folder.is_none().then(|| std::io::Cursor::new(*data));
        writer.push_archive_entry(entry, data).unwrap();
    }
    writer.finish().unwrap();
}

pub(super) fn add_folder(archive: &Path) -> Result<(), String> {
    let created = archive::create_archive_directory_with_quality(&archive.join("new"), "normal");
    created.map_err(|error| error.to_string())
}

/// The extension says what opens a file: that of the link, as on a disk.
pub fn a_file_opens_under_the_name_of_its_link() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        let items = [
            File("data/setup.exe", "program"),
            link("invoice.pdf", "data/setup.exe"),
            link("docs/chain.txt", "../invoice.pdf"),
            Hard("same.doc", "data/setup.exe"),
        ];
        for archive in every_format(temp.path(), &items) {
            archive::with_archive_cache_base_for_tests(&base, || {
                let mut names = vec!["invoice.pdf", "docs/chain.txt", "data/setup.exe"];
                if holds_hard_links(&archive) {
                    names.push("same.doc");
                }
                for name in names {
                    let opened = archive::prepare_archive_file_for_open(&archive.join(name));
                    let opened = opened.unwrap();
                    assert_eq!(opened.file_name(), Path::new(name).file_name());
                    assert_eq!(fs::read(&opened).unwrap(), b"program", "{archive:?}");
                    let folder = fs::read_dir(opened.parent().unwrap()).unwrap();
                    assert_eq!(folder.count(), 1, "{archive:?} {name}");
                }
            });
        }
    });
}

pub fn a_folder_that_only_holds_links_is_copied() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let creates = creates_links(temp.path());
        let items = [File("a.txt", "a"), link("only/deep/link", "../../a.txt")];
        let copy = |archive: &Path, names: &[&str], folder: &Path| {
            FileOperationManager::perform_copy(
                &operation(FileOpType::Copy),
                names.iter().map(|name| archive.join(name)).collect(),
                Some(folder.to_path_buf()),
                false,
                None,
            )
        };
        for (index, archive) in every_format(temp.path(), &items).iter().enumerate() {
            let folder = temp.path().join(format!("out-{index}"));
            fs::create_dir(&folder).unwrap();
            let causes = left(copy(archive, &["only", "a.txt"], &folder));
            let mut expected = vec!["a.txt", "only", "only/deep"];
            if creates {
                assert_eq!(causes, BTreeMap::new());
                expected.push("only/deep/link");
            } else {
                assert_eq!(causes, BTreeMap::from([(MemberLeft::RightMissing, 1)]));
            }
            let copied: Vec<_> = contents(&folder).into_keys().collect();
            assert_eq!(copied, expected, "{archive:?}");
        }
        // A file that bears the name of the folder: the link goes, and nothing else.
        let archive = temp.path().join("taken.tar");
        write_tar(
            &archive,
            &[File("a", "a"), File("b", "b"), link("a/l", "../b")],
        );
        let folder = temp.path().join("taken");
        fs::create_dir(&folder).unwrap();
        copy(&archive, &["b"], &folder).unwrap();
        assert_eq!(contents(&folder).len(), 1);
    });
}

/// 7-Zip on Windows keeps nothing of a linked folder but a folder with the mark of links.
pub fn a_linked_folder_of_windows_is_told_and_never_lost() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for name in ["linked.7z", "linked.zip"] {
            let archive = temp.path().join(name);
            // OneDrive puts the same mark on real folders.
            let members = [
                ("cloud/", 0x410, &b""[..]),
                ("cloud/a.txt", 0x20, b"a"),
                ("plain/", 0x10, b""),
                ("junction/", 0x410, b""),
            ];
            write_with_attributes(&archive, &members);
            let entries = listed(&archive, "");
            for entry in &entries {
                let link = entry.name == "junction";
                assert_eq!(entry.is_broken_link, link, "{name} {}", entry.name);
                assert_eq!(entry.is_dir, !link, "{name} {}", entry.name);
                let unreadable = entry.archive_member.as_deref();
                assert_eq!(
                    unreadable == Some(&ArchiveMember::UnreadableLink),
                    link,
                    "{name}"
                );
            }
            let output = temp.path().join(format!("out-{name}"));
            let causes = left(extract(&archive, &output));
            assert_eq!(causes, BTreeMap::from([(MemberLeft::Unreadable, 1)]));
            let extracted: Vec<_> = contents(&output).into_keys().collect();
            assert_eq!(extracted, ["cloud", "cloud/a.txt", "plain"], "{name}");
            let original = fs::read(&archive).unwrap();
            let refused = add_folder(&archive).unwrap_err();
            let held = ArchiveHoldsLinks::from_message(&refused).unwrap();
            assert_eq!(held.trim_end_matches('/'), "junction", "{name}");
            assert!(fs::read(&archive).unwrap() == original);
            // Without the link, the archive is changed as any other.
            write_with_attributes(&archive, &members[..3]);
            add_folder(&archive).unwrap();
            assert_eq!(listed(&archive, "").len(), 3, "{name}");
        }
    });
}

/// Windows marks the files it deduplicates, or keeps online, as it marks links.
pub fn a_small_file_served_by_a_driver_is_no_link() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for name in ["served.7z", "served.zip"] {
            let archive = temp.path().join(name);
            let members = [
                ("served.txt", 0x420, &b"content"[..]),
                ("b.txt", 0x20, b"b"),
            ];
            write_with_attributes(&archive, &members);
            add_folder(&archive).unwrap();
            let output = temp.path().join(format!("out-{name}"));
            extract(&archive, &output).unwrap();
            let content = contents(&output);
            assert_eq!(content["served.txt"], "content", "{name}");
            assert_eq!(content.len(), 3, "{name}");
            // The data of a link make one, which a change keeps.
            let data = windows_link("b.txt");
            write_with_attributes(&archive, &[("l", 0x420, &data), members[1]]);
            add_folder(&archive).unwrap();
            let entries = listed(&archive, "");
            let link = entries.iter().find(|entry| entry.name == "l").unwrap();
            assert!(link.is_symlink, "{name}");
        }
    });
}

/// Such a file is only written at its end: what a try that failed left of it is written over.
pub fn a_small_file_kept_until_its_end_is_written_again() {
    use crate::archive_questions::answering;
    use oxyde_fs::systems::file_ops::{FailureAnswer, FileOperation};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for name in ["served.7z", "served.zip"] {
            let archive = temp.path().join(name);
            let members = [
                ("served.txt", 0x420, &b"content"[..]),
                ("b.txt", 0x20, b"b"),
            ];
            write_with_attributes(&archive, &members);
            let output = temp.path().join(format!("out-{name}"));
            let sources = vec![archive.clone()];
            let op = FileOperation::new(FileOpType::Extract, sources.clone(), None, None)
                .asking_about_failures();
            let mut failures = 0;
            let (result, asked) = with_hook_for_tests(
                move |stage, _, _| {
                    if stage == Stage::KeptBlockWritten && failures < 2 {
                        failures += 1;
                        return Err(std::io::Error::other("The disk failed"));
                    }
                    Ok(())
                },
                || {
                    answering(
                        op,
                        |_| FailureAnswer::Retry,
                        |op| {
                            FileOperationManager::perform_extract(op, sources, Some(output.clone()))
                        },
                    )
                },
            );
            result.unwrap();
            let errors: Vec<_> = asked.iter().map(|item| item.cause.as_str()).collect();
            assert!(
                errors.len() == 2 && errors.iter().all(|it| it.contains("The disk failed")),
                "{name}: {errors:?}"
            );
            let content = contents(&output);
            assert_eq!(content["served.txt"], "content", "{name}");
            assert_eq!(content.len(), 2, "{name}");
        }
    });
}

/// Linux takes 4,095 bytes, some volumes 1,024: the others of the archive are created.
pub fn a_target_too_long_for_the_disk_stops_nothing() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        let long = "./".repeat(2045) + "a.txt/";
        assert_eq!(long.len(), 4096);
        let items = [
            File("a.txt", "a"),
            link("long", &long),
            link("short", "a.txt"),
        ];
        let archive = temp.path().join("a.tar");
        write_tar(&archive, &items);
        let output = temp.path().join("output");
        // The rule stops it before Windows does.
        let cause = if cfg!(windows) {
            MemberLeft::Outside
        } else {
            MemberLeft::TooLong
        };
        assert_eq!(
            left(extract(&archive, &output)),
            BTreeMap::from([(cause, 1)])
        );
        assert_eq!(contents(&output)["short"], "-> a.txt");
    });
}

pub fn following_links_can_be_stopped() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        // 7-Zip keeps the targets in the content: each is read on its own.
        let items = [
            File("docs/a.txt", "a"),
            link("l0", "docs"),
            link("l1", "l0"),
            link("l2", "l1"),
            link("l3", "l2"),
        ];
        let archive = temp.path().join("a.7z");
        write_seven(&archive, &items, false, false);
        // How many reads of the archive the workers asked for, given up at the first or not.
        let list = |given_up: bool| {
            let reads = Arc::new(AtomicUsize::new(0));
            let seen = reads.clone();
            let result = with_hook_for_tests(
                move |stage, _, _| {
                    if stage == Stage::BrokerBeforeSourceRead {
                        seen.fetch_add(1, Ordering::Relaxed);
                    }
                    Ok(())
                },
                || {
                    archive::list_archive_contents_checked(
                        archive.to_string_lossy().into_owned(),
                        "l3".into(),
                        &|| match given_up && reads.load(Ordering::Relaxed) > 0 {
                            true => Err(std::io::Error::other("given up")),
                            false => Ok(()),
                        },
                    )
                },
            );
            (result, reads.load(Ordering::Relaxed))
        };
        let (listed, all) = list(false);
        assert_eq!(listed.unwrap().len(), 1);
        let (listed, reads) = list(true);
        let error = listed.unwrap_err().to_string();
        assert!(error.contains("given up"), "{error}");
        assert!(reads <= all / 3, "{reads} of {all}");
    });
}

/// Nothing but links: the report counts what was asked for, not what the archive holds.
pub fn a_selection_of_links_counts_them_alone() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let items = [
            File("a.txt", "a"),
            File("b.txt", "b"),
            link("one", "../a.txt"),
            link("two", "/b.txt"),
        ];
        let archive = temp.path().join("a.tar");
        write_tar(&archive, &items);
        let folder = temp.path().join("out");
        fs::create_dir(&folder).unwrap();
        let op = operation(FileOpType::Copy);
        let result = FileOperationManager::perform_copy(
            &op,
            vec![archive.join("one"), archive.join("two")],
            Some(folder),
            false,
            None,
        );
        let told = FilesNotGiven::from_message(&result.unwrap_err()).unwrap();
        assert_eq!((told.failed, told.total), (2, 2));
        let op = op.lock().unwrap();
        assert_eq!(
            (op.total_files, op.total_bytes, op.processed_bytes),
            (0, 0, 0)
        );
    });
}
