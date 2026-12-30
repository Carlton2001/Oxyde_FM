//! What a drag out of an archive writes, through the real workers: each member into the
//! folder the drag names, two of one name apart, the links left out told.
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation, FileOperationManager};
#[cfg(target_os = "linux")]
use oxyde_platform_linux::platform::fixtures::ArchiveWorkers;
#[cfg(target_os = "windows")]
use oxyde_platform_windows::platform::fixtures::ArchiveWorkers;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[ctor::ctor(unsafe)]
fn install_test_platform() {
    #[cfg(target_os = "windows")]
    oxyde_platform_windows::platform::install();
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install();
    oxyde_archive::systems::archive_operations::install();
}

fn archive(path: &Path) {
    let file = flate2::write::GzEncoder::new(
        fs::File::create(path).unwrap(),
        flate2::Compression::default(),
    );
    let mut tar = tar::Builder::new(file);
    for (name, content) in [
        ("first/note.txt", "first"),
        ("second/note.txt", "second"),
        ("third/other.txt", "third"),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, name, content.as_bytes())
            .unwrap();
    }
    let mut link = tar::Header::new_gnu();
    link.set_entry_type(tar::EntryType::Symlink);
    link.set_size(0);
    link.set_mode(0o644);
    link.set_mtime(1_600_000_000);
    tar.append_link(&mut link, "third/out", "../../outside")
        .unwrap();
    tar.into_inner().unwrap().finish().unwrap();
}

#[test]
fn dragged_members_are_written_where_the_drag_names_them() {
    ArchiveWorkers::from_env().run(|| {
        let root = tempfile::tempdir().unwrap();
        let packed = root.path().join("packed.tar.gz");
        archive(&packed);
        let before = fs::read(&packed).unwrap();
        let staging = root.path().join("staging");
        for folder in ["0", "1"] {
            fs::create_dir_all(staging.join(folder)).unwrap();
        }
        // As selected from a search: two files of one name, and the folder of one.
        let sources: Vec<PathBuf> = ["first/note.txt", "second/note.txt", "third"]
            .iter()
            .map(|member| {
                member
                    .split('/')
                    .fold(packed.clone(), |path, part| path.join(part))
            })
            .collect();
        let folders: HashMap<PathBuf, PathBuf> = sources
            .iter()
            .zip(["0", "1", "0"])
            .map(|(source, folder)| (source.clone(), PathBuf::from(folder)))
            .collect();
        let op = Arc::new(Mutex::new(
            FileOperation::new(
                FileOpType::Copy,
                sources.clone(),
                Some(staging.clone()),
                None,
            )
            .for_drag(folders),
        ));
        let told =
            FileOperationManager::perform_copy(&op, sources, Some(staging.clone()), false, None)
                .unwrap_err();
        let read = |path: &str| fs::read_to_string(staging.join(path)).unwrap();
        assert_eq!(read("0/note.txt"), "first");
        assert_eq!(read("1/note.txt"), "second");
        assert_eq!(read("0/third/other.txt"), "third");
        assert!(staging.join("0/third/out").symlink_metadata().is_err());
        // The link climbs out of its member: left out and told, and nothing else is missing.
        assert!(told.contains("third/out"));
        assert_eq!(op.lock().unwrap().without_left_out(), Err(told));
        assert_eq!(fs::read(&packed).unwrap(), before);
        assert_eq!(fs::read_dir(&staging).unwrap().count(), 2);
    });
}
