use super::*;
use crate::models::CommandError;
use std::cell::Cell;
use std::sync::Arc;

type Index<'a> = Box<dyn Fn(&Path) -> Result<Vec<FileEntry>, CommandError> + 'a>;

fn read(
    root: &Path,
    found: &[FileEntry],
    archives: &HashMap<PathBuf, FileStamp>,
    index: Index<'_>,
) -> Vec<FileEntry> {
    let cancel = AtomicBool::new(false);
    read_again_with_indexer(root, found, archives, &cancel, &|path, _| index(path)).unwrap()
}

fn unused() -> Index<'static> {
    Box::new(|path| panic!("listed {}", path.display()))
}

fn entry(path: &Path) -> FileEntry {
    crate::models::get_file_entry_from_path(path).unwrap()
}

fn paths(entries: &[FileEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.path.as_str()).collect()
}

fn member(archive: &Path, name: &str, size: u64) -> FileEntry {
    FileEntry {
        name: name.into(),
        path: path_text::encode(&archive.join(name)),
        archive_path: Some(Arc::new(archive.to_path_buf())),
        size,
        ..Default::default()
    }
}

fn stamp(path: &Path) -> FileStamp {
    FileStamp::from_metadata(&std::fs::metadata(path).unwrap()).unwrap()
}

#[test]
fn what_is_gone_leaves_and_the_rest_is_as_it_is_now() {
    let temp = tempfile::tempdir().unwrap();
    let at = |name: &str| temp.path().join(name);
    for name in ["c.txt", "a.txt", "b.txt"] {
        std::fs::write(at(name), b"old").unwrap();
    }
    std::fs::create_dir(at("folder")).unwrap();
    let found: Vec<_> = ["c.txt", "a.txt", "folder", "b.txt"]
        .map(|name| entry(&at(name)))
        .into();
    std::fs::write(at("a.txt"), b"longer than before").unwrap();
    std::fs::remove_file(at("b.txt")).unwrap();
    let left = read(temp.path(), &found, &HashMap::new(), unused());
    assert_eq!(paths(&left), paths(&found[..3]));
    assert_eq!(left[1].size, 18);
    assert_eq!(left[1].content_stamp, Some(stamp(&at("a.txt"))));
    assert!(left[2].is_dir);
    // The file put back, as undoing its deletion does, is found again.
    std::fs::write(at("b.txt"), b"old").unwrap();
    let left = read(temp.path(), &found, &HashMap::new(), unused());
    assert_eq!(paths(&left), paths(&found));
}

#[test]
fn a_folder_with_many_results_is_read_as_each_of_them_would_be() {
    let temp = tempfile::tempdir().unwrap();
    let results = LISTED_FROM * 8;
    // Alone in one folder, and lost among more files than are listed for them in the other.
    for (folder, others) in [("few", 0), ("many", results * LISTED_PER_RESULT)] {
        let folder = temp.path().join(folder);
        std::fs::create_dir(&folder).unwrap();
        for index in 0..others {
            std::fs::write(folder.join(format!("other-{index}")), b"").unwrap();
        }
        let at = |index: usize| folder.join(format!("result-{index:02}.txt"));
        for index in 0..results {
            std::fs::write(at(index), b"old").unwrap();
        }
        // The folder itself, an entry of another one, comes between its files.
        let mut found: Vec<_> = (0..results).rev().map(|index| entry(&at(index))).collect();
        found.insert(3, entry(&folder));
        std::fs::remove_file(at(5)).unwrap();
        std::fs::write(at(6), b"longer than before").unwrap();
        let left = read(temp.path(), &found, &HashMap::new(), unused());
        let gone = path_text::encode(&at(5));
        let expected: Vec<_> = paths(&found)
            .into_iter()
            .filter(|path| *path != gone)
            .collect();
        assert_eq!(paths(&left), expected);
        for now in &left {
            assert_eq!(now.size, entry(Path::new(&now.path)).size, "{}", now.path);
        }
    }
}

#[test]
fn a_file_in_place_of_its_folder_leaves_nothing_found_in_it() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.txt"), b"a").unwrap();
    let found = [entry(&folder.join("a.txt"))];
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::write(&folder, b"a file now").unwrap();
    let left = read(temp.path(), &found, &HashMap::new(), unused());
    assert!(left.is_empty());
}

#[test]
fn an_archive_is_listed_again_only_once_written() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("papers.zip");
    std::fs::write(&archive, b"first").unwrap();
    let found = [
        member(&archive, "invoice.pdf", 1),
        member(&archive, "invoice.txt", 2),
    ];
    let known = HashMap::from([(archive.clone(), stamp(&archive))]);
    let left = read(temp.path(), &found, &known, unused());
    assert_eq!(paths(&left), paths(&found));

    // A member deleted from Oxyde rewrites the archive.
    std::fs::write(&archive, b"rewritten").unwrap();
    let listed = Cell::new(0);
    let index: Index<'_> = Box::new(|path| {
        listed.set(listed.get() + 1);
        Ok(vec![member(path, "invoice.txt", 5), member(path, "b", 1)])
    });
    let left = read(temp.path(), &found, &known, index);
    assert_eq!(listed.get(), 1);
    assert_eq!(paths(&left), paths(&found[1..]));
    assert_eq!(left[0].size, 5);

    // It cannot be listed any more: what was found stays.
    let refused: Index<'_> = Box::new(|_| Err(CommandError::ArchiveError("busy".into())));
    let left = read(temp.path(), &found, &known, refused);
    assert_eq!(paths(&left), paths(&found));

    std::fs::remove_file(&archive).unwrap();
    let left = read(temp.path(), &found, &known, unused());
    assert!(left.is_empty());
}

#[test]
fn a_cancelled_reading_tells_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("a.txt");
    std::fs::write(&file, b"a").unwrap();
    let cancel = AtomicBool::new(true);
    assert!(read_again(temp.path(), &[entry(&file)], &HashMap::new(), &cancel).is_none());
}
