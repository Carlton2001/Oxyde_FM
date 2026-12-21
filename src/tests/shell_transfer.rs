use crate::platform::{self, fixtures};
use std::path::{Path, PathBuf};
#[test]
#[ignore = "checks the Explorer Shell transfer consumer using generated fixtures, without replacing the clipboard"]
fn native_shell_data_object_preserves_trash_names_and_metadata() {
    let _apartment = fixtures::apartment();
    let root = tempfile::tempdir().unwrap();
    let originals: Vec<_> = [
        "Rapport école 🦀.txt",
        "Raccourci école.lnk",
        "Lien école.url",
        "Dossier école",
    ]
    .iter()
    .map(|name| root.path().join(name))
    .collect();
    for source in &originals[..3] {
        std::fs::write(source, b"Shell transfer fixture").unwrap();
    }
    std::fs::create_dir(&originals[3]).unwrap();
    std::fs::write(originals[3].join("contenu.txt"), b"nested Shell fixture").unwrap();
    platform::platform().shell_delete(&originals, true).unwrap();
    struct Cleanup(Vec<platform::TrashTransferEntry>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let entries = self.0.clone();
            let _ = std::thread::spawn(move || {
                if let Ok(items) = crate::commands::ops::list_trash() {
                    let ids = items
                        .into_iter()
                        .filter(|item| {
                            entries
                                .iter()
                                .any(|entry| entry.original_path == Path::new(&item.original_path))
                        })
                        .map(|item| item.path)
                        .collect();
                    let _ = tokio::runtime::Runtime::new()
                        .unwrap()
                        .block_on(crate::commands::ops::restore_items(ids));
                    // Only sidecars captured for this generated fixture.
                    for entry in entries {
                        if !entry.path.exists()
                            && platform::platform()
                                .trash_original_path(&entry.path)
                                .as_ref()
                                == Some(&entry.original_path)
                        {
                            let _ = std::fs::remove_file(entry.metadata_path);
                        }
                    }
                }
            })
            .join();
        }
    }
    let items = crate::commands::ops::list_trash().unwrap();
    let physical: Vec<_> = originals
        .iter()
        .map(|source| {
            PathBuf::from(
                &items
                    .iter()
                    .find(|item| Path::new(&item.original_path) == *source)
                    .unwrap()
                    .path,
            )
        })
        .collect();
    let entries = platform::platform()
        .trash_transfer_entries(&physical)
        .unwrap();
    let _cleanup = Cleanup(entries.clone());
    for cut in [false, true] {
        let destination = root.path().join(if cut { "move" } else { "copy" });
        std::fs::create_dir(&destination).unwrap();
        fixtures::shell_transfer(&physical, &destination, cut);
        for source in &originals[..3] {
            assert_eq!(
                std::fs::read(destination.join(source.file_name().unwrap())).unwrap(),
                b"Shell transfer fixture"
            );
        }
        assert_eq!(
            std::fs::read(
                destination
                    .join(originals[3].file_name().unwrap())
                    .join("contenu.txt")
            )
            .unwrap(),
            b"nested Shell fixture"
        );
        assert_eq!(
            std::fs::read_dir(&destination).unwrap().count(),
            originals.len()
        );
        for entry in &entries {
            assert_eq!(entry.path.exists(), !cut);
            if !cut {
                assert!(entry.metadata_path.exists());
            }
        }
    }
    let remaining = crate::commands::ops::list_trash().unwrap();
    assert!(remaining
        .iter()
        .all(|item| !physical.contains(&PathBuf::from(&item.path))));
}
