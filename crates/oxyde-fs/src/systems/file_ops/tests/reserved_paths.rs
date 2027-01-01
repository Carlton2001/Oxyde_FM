use super::super::{FileOpType, FileOperation, FileOperationManager};
use super::reserved;
use std::path::{Path, PathBuf};

/// Each folder is read once, for the same result as when each path is taken alone.
#[test]
fn paths_of_shared_folders_reserve_what_they_would_alone() {
    let mut names = vec![
        "a.txt",
        "sub/../b.txt",
        "../up.txt",
        "./dot.txt",
        "Été ΟΔΟΣ/ΟΔΟΣ",
        "photos.zip",
        "photos.zip/inner/c.txt",
        "photos.zip/in.7z/d.txt",
        "folder/",
        "..",
        "",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect::<Vec<_>>();
    names.push("mtp://Phone/Interne/DCIM/IMG_1.JPG".into());
    let roots: &[&str] = if cfg!(windows) {
        &[
            r"C:\",
            r"C:\Dossier",
            r"\\?\C:\Dossier",
            r"\\Server\Share",
            r"\\?\UNC\Server\Share\x",
        ]
    } else {
        &["/", "/home/Dossier"]
    };
    let rooted = roots
        .iter()
        .flat_map(|root| names.iter().map(move |name| Path::new(root).join(name)));
    let mut sources: Vec<PathBuf> = rooted.chain(names.iter().cloned()).collect();
    sources.extend(roots.iter().map(PathBuf::from));
    let operation = FileOperation::new(FileOpType::Delete, sources.clone(), None, None);
    let alone: Vec<String> = sources.iter().map(|path| reserved(path).text).collect();
    assert_eq!(FileOperationManager::reserved_paths(&operation), alone);
}
