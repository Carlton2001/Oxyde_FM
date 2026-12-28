use super::*;
use crate::platform::windows_reparse_tests::junction;

/// A folder as Documents, whose `My Music` leads elsewhere.
fn documents(root: &Path) -> PathBuf {
    let (folder, outside) = (root.join("Documents"), root.join("outside"));
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(folder.join("sub/data.txt"), b"data").unwrap();
    std::fs::write(outside.join("witness"), b"outside").unwrap();
    let music = folder.join("My Music");
    junction(&music, &outside);
    // Hidden and system.
    oxyde_platform_windows::platform::platform()
        .set_fixture_file_attributes(&music, 0x6)
        .unwrap();
    folder
}

fn names(archive: &Path) -> Vec<String> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(archive).unwrap()).unwrap();
    let mut names: Vec<_> = (0..archive.len())
        .map(|index| {
            archive
                .by_index(index)
                .unwrap()
                .name()
                .unwrap()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

const DOCUMENTS: [&str; 3] = ["Documents/", "Documents/sub/", "Documents/sub/data.txt"];

#[::core::prelude::v1::test]
fn a_link_kept_for_old_programs_stays_out_of_the_archive_and_any_other_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let folder = documents(root.path());
    let archive = root.path().join("documents.zip");
    let compress = || {
        FileOperationManager::perform_compress(
            &operation(),
            vec![folder.clone()],
            Some(archive.clone()),
        )
    };
    compress().unwrap();
    assert_eq!(names(&archive), DOCUMENTS);
    std::fs::remove_file(&archive).unwrap();
    junction(&folder.join("sub/link"), &root.path().join("outside"));
    let error = compress().unwrap_err();
    assert!(
        crate::models::error::ArchiveLinkRefusal::from_message(&error).is_some(),
        "{error}"
    );
    assert!(!archive.exists());
}

#[::core::prelude::v1::test]
fn a_move_into_an_archive_leaves_the_link_kept_for_old_programs() {
    let root = tempfile::tempdir().unwrap();
    let folder = documents(root.path());
    let archive = root.path().join("target.zip");
    FileOperationManager::perform_compress(&operation(), vec![], Some(archive.clone())).unwrap();
    crate::systems::archive_operations::transfer::transfer_with(
        &operation(),
        vec![folder.clone()],
        Some(archive.clone()),
        true,
        None,
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(names(&archive), DOCUMENTS);
    let left = std::fs::read_dir(&folder).unwrap();
    let left: Vec<_> = left.map(|item| item.unwrap().file_name()).collect();
    assert_eq!(left, ["My Music"]);
    let outside = root.path().join("outside/witness");
    assert_eq!(std::fs::read(outside).unwrap(), b"outside");
}
