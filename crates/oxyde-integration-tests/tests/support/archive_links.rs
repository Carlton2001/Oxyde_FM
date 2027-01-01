//! Archives that hold links, the hostile ones first: what is created, where it may lead, what
//! is told, and what each action does of a link.
use super::{native, operation};
use oxyde_archive::commands::{archive, io};
use oxyde_archive::utils::archive_mutation_test::{with_hook_for_tests, Stage};
use oxyde_core::models::error::{ArchiveHoldsLinks, ArchiveLinkIssue, FilesNotGiven, MemberLeft};
use oxyde_core::models::file_entry::FileEntry;
use oxyde_fs::systems::file_ops::{FileOpType, FileOperationManager};
use std::collections::{BTreeMap, BTreeSet};
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    sync::atomic::Ordering,
};
use tar::EntryType;

#[path = "archive_links/administered.rs"]
pub mod administered;
#[path = "archive_links/awkward.rs"]
pub mod awkward;
#[path = "archive_links/changes.rs"]
pub mod changes;
#[path = "archive_links/extras.rs"]
pub mod extras;
#[path = "archive_links/one_file.rs"]
pub mod one_file;

/// The members of a fixture, in the archive's order.
#[derive(Clone)]
enum Item {
    Folder(&'static str),
    File(&'static str, &'static str),
    Link(&'static str, String),
    Hard(&'static str, &'static str),
    Pipe(&'static str),
}
use Item::*;

fn link(name: &'static str, target: &str) -> Item {
    Link(name, target.to_owned())
}

/// Raw headers: no writer refuses the paths and the targets of a hostile archive.
fn tar_bytes(items: &[Item]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for item in items {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_mtime(1_600_000_000);
        let (name, kind, target, data) = match item {
            Folder(name) => (name, EntryType::Directory, "", ""),
            File(name, data) => (name, EntryType::Regular, "", *data),
            Link(name, target) => (name, EntryType::Symlink, target.as_str(), ""),
            Hard(name, target) => (name, EntryType::Link, *target, ""),
            Pipe(name) => (name, EntryType::Fifo, "", ""),
        };
        if !name.is_empty() && kind == EntryType::Directory {
            header.set_mode(0o755);
        }
        header.set_entry_type(kind);
        header.set_size(data.len() as u64);
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        if target.len() <= 100 {
            header.as_mut_bytes()[157..157 + target.len()].copy_from_slice(target.as_bytes());
        } else {
            tar.append_pax_extensions([("linkpath", target.as_bytes())])
                .unwrap();
        }
        header.set_cksum();
        tar.append(&header, data.as_bytes()).unwrap();
    }
    tar.into_inner().unwrap()
}

fn write_tar(path: &Path, items: &[Item]) {
    fs::write(path, tar_bytes(items)).unwrap();
}

fn write_tar_gz(path: &Path, items: &[Item]) {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar_bytes(items)).unwrap();
    fs::write(path, gz.finish().unwrap()).unwrap();
}

/// A link has its own date, which a TAR gives.
fn assert_dated(archive: &Path, link: &Path) {
    if archive.to_string_lossy().contains(".tar") {
        let modified = link.symlink_metadata().unwrap().modified().unwrap();
        let since = modified.duration_since(std::time::UNIX_EPOCH).unwrap();
        assert_eq!(since.as_secs(), 1_600_000_000, "{link:?}");
    }
}

/// As `zip -y` writes them: the target is the content. Hard links do not exist there.
fn write_zip(path: &Path, items: &[Item]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for item in items {
        match item {
            Folder(name) => zip.add_directory(*name, options).unwrap(),
            File(name, data) => {
                zip.start_file(*name, options).unwrap();
                zip.write_all(data.as_bytes()).unwrap();
            }
            Link(name, target) => zip.add_symlink(*name, target.as_str(), options).unwrap(),
            Hard(..) | Pipe(_) => {}
        }
    }
    zip.finish().unwrap();
}

/// The data Windows records for a symbolic link, which 7-Zip stores there as its content.
fn windows_link(target: &str) -> Vec<u8> {
    let name: Vec<u8> = target.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let length = name.len() as u16;
    let mut data = 0xA000_000Cu32.to_le_bytes().to_vec();
    data.extend((12 + 2 * length).to_le_bytes());
    data.extend([0, 0]);
    for field in [0, length, length, length] {
        data.extend(field.to_le_bytes());
    }
    data.extend(1u32.to_le_bytes());
    data.extend(&name);
    data.extend(&name);
    data
}

/// As `7z -snl` writes them, on Linux or on Windows.
fn write_seven(path: &Path, items: &[Item], windows: bool, solid: bool) {
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, SourceReader};
    let mut writer = ArchiveWriter::create(path).unwrap();
    let mut files = Vec::new();
    for item in items {
        let (mut entry, attributes, data) = match item {
            Folder(name) => {
                writer
                    .push_archive_entry(ArchiveEntry::new_directory(name), None::<&[u8]>)
                    .unwrap();
                continue;
            }
            File(name, data) => (ArchiveEntry::new_file(name), 0x20, data.as_bytes().to_vec()),
            Link(name, target) if windows => {
                (ArchiveEntry::new_file(name), 0x420, windows_link(target))
            }
            Link(name, target) => (
                ArchiveEntry::new_file(name),
                0x8000 | 0o120777 << 16,
                target.as_bytes().to_vec(),
            ),
            Hard(..) | Pipe(_) => continue,
        };
        entry.has_windows_attributes = true;
        entry.windows_attributes = attributes;
        files.push((entry, data));
    }
    if solid {
        let (entries, readers) = files
            .into_iter()
            .map(|(entry, data)| (entry, SourceReader::new(std::io::Cursor::new(data))))
            .unzip();
        writer.push_archive_entries(entries, readers).unwrap();
    } else {
        for (entry, data) in files {
            writer
                .push_archive_entry(entry, Some(std::io::Cursor::new(data)))
                .unwrap();
        }
    }
    writer.finish().unwrap();
}

/// A RAR 5 block, from its start to the end of its header.
struct RarBlock {
    start: usize,
    header: std::ops::Range<usize>,
}

fn vint(bytes: &[u8], at: &mut usize) -> u64 {
    let mut value = 0;
    for shift in (0..).step_by(7) {
        let byte = bytes[*at];
        *at += 1;
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            break;
        }
    }
    value
}

fn rar_blocks(bytes: &[u8]) -> Vec<RarBlock> {
    let (mut blocks, mut start) = (Vec::new(), 8);
    while start < bytes.len() {
        let mut at = start + 4;
        let size = vint(bytes, &mut at) as usize;
        let header = at..at + size;
        let _kind = vint(bytes, &mut at);
        let flags = vint(bytes, &mut at);
        if flags & 1 != 0 {
            vint(bytes, &mut at);
        }
        let data = if flags & 2 != 0 {
            vint(bytes, &mut at) as usize
        } else {
            0
        };
        let next = header.end + data;
        blocks.push(RarBlock { start, header });
        start = next;
    }
    blocks
}

/// RAR 5, whose writer only knows Unix links: `Hard` are made from them, by the kind of their
/// record. `hard`: 4 for a hard link, 5 for a copy.
fn write_rar(path: &Path, items: &[Item], hard: u8) {
    let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50);
    let mut patched = Vec::new();
    for item in items {
        match item {
            Folder(name) => builder.add_directory(name.as_bytes().to_vec(), None, None),
            File(name, data) => builder.add_bytes(
                name.as_bytes().to_vec(),
                data.as_bytes().to_vec(),
                None,
                None,
            ),
            Link(name, target) => builder.add_unix_symlink(
                name.as_bytes().to_vec(),
                target.as_bytes().to_vec(),
                false,
                None,
                None,
            ),
            Hard(name, target) => {
                patched.push(*target);
                builder.add_unix_symlink(
                    name.as_bytes().to_vec(),
                    target.as_bytes().to_vec(),
                    false,
                    None,
                    None,
                )
            }
            Pipe(_) => Ok(()),
        }
        .unwrap();
    }
    let mut bytes = builder.to_bytes().unwrap();
    for target in patched {
        // Record 5: its kind, no flag, then the length of the target and its text.
        let wanted = [&[5, 1, 0, target.len() as u8][..], target.as_bytes()].concat();
        let block = rar_blocks(&bytes)
            .into_iter()
            .find_map(|block| {
                let at = bytes[block.header.clone()]
                    .windows(wanted.len())
                    .position(|part| part == wanted)?;
                Some((block.header.start + at + 1, block))
            })
            .expect("a link record");
        let (kind, RarBlock { start, header }) = block;
        bytes[kind] = hard;
        let mut crc = flate2::Crc::new();
        crc.update(&bytes[start + 4..header.end]);
        bytes[start..start + 4].copy_from_slice(&crc.sum().to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

/// The same members in every format that holds links.
fn every_format(folder: &Path, items: &[Item]) -> Vec<PathBuf> {
    let path = |name: &str| folder.join(name);
    write_tar(&path("a.tar"), items);
    write_tar_gz(&path("a.tar.gz"), items);
    write_zip(&path("a.zip"), items);
    write_seven(&path("unix.7z"), items, false, false);
    write_seven(&path("solid.7z"), items, false, true);
    write_seven(&path("windows.7z"), items, true, true);
    write_rar(&path("a.rar"), items, 4);
    [
        "a.tar",
        "a.tar.gz",
        "a.zip",
        "unix.7z",
        "solid.7z",
        "windows.7z",
        "a.rar",
    ]
    .map(path)
    .to_vec()
}

fn holds_hard_links(archive: &Path) -> bool {
    let name = archive.file_name().unwrap().to_str().unwrap();
    name.contains(".tar") || name.ends_with(".rar")
}

fn runtime() -> tokio::runtime::Runtime {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    runtime.build().unwrap()
}

fn extract(archive: &Path, target: &Path) -> Result<(), String> {
    FileOperationManager::perform_extract(
        &operation(FileOpType::Extract),
        vec![archive.to_path_buf()],
        Some(target.to_path_buf()),
    )
}

fn left(result: Result<(), String>) -> BTreeMap<MemberLeft, usize> {
    match result {
        Ok(()) => BTreeMap::new(),
        Err(message) => {
            let left = FilesNotGiven::from_message(&message).unwrap_or_else(|| panic!("{message}"));
            let causes: BTreeMap<_, _> = left.archived.into_iter().collect();
            assert_eq!(left.failed, causes.values().sum::<usize>());
            causes
        }
    }
}

/// Every item below `folder`, no link followed, with the content of files and the target
/// of links, `/` between names.
fn contents(folder: &Path) -> BTreeMap<String, String> {
    walkdir::WalkDir::new(folder)
        .follow_links(false)
        .min_depth(1)
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.path().strip_prefix(folder).unwrap();
            let name = name.to_str().unwrap().replace('\\', "/");
            let kind = entry.file_type();
            let content = if kind.is_symlink() {
                let target = fs::read_link(entry.path()).unwrap();
                format!("-> {}", target.to_str().unwrap().replace('\\', "/"))
            } else if kind.is_dir() {
                "folder".into()
            } else {
                fs::read_to_string(entry.path()).unwrap()
            };
            (name, content)
        })
        .collect()
}

/// No link below `folder` may lead out of it, whatever the others do.
fn assert_confined(folder: &Path) {
    for (name, content) in contents(folder) {
        let Some(target) = content.strip_prefix("-> ") else {
            continue;
        };
        let mut depth = Path::new(&name).components().count() as isize - 1;
        let mut named = false;
        for part in Path::new(target).components() {
            match part {
                Component::ParentDir => {
                    assert!(!named, "{name} {target}");
                    depth -= 1;
                }
                Component::Normal(_) => named = true,
                Component::CurDir => {}
                _ => panic!("{name} leads to {target}"),
            }
            assert!(depth >= 0, "{name} leads to {target}");
        }
        let real = fs::canonicalize(folder).unwrap();
        if let Ok(reached) = fs::canonicalize(folder.join(&name)) {
            assert!(reached.starts_with(&real), "{name} reaches {reached:?}");
        }
    }
}

/// Whether this account may create symbolic links: Windows without the developer mode refuses.
fn creates_links(folder: &Path) -> bool {
    let probe = folder.join("probe-link");
    #[cfg(unix)]
    std::os::unix::fs::symlink("x", &probe).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file("x", &probe).is_err() {
        return false;
    }
    fs::remove_file(&probe).unwrap();
    true
}

pub fn a_link_never_leads_out_of_the_extracted_folder() {
    let long = "a/".repeat(2_100);
    let hostile = [
        "/etc/passwd",
        r"C:\Windows",
        "C:/Windows",
        r"\\server\share",
        "//server/share",
        r"\??\C:\Windows",
        "..",
        "../..",
        "../victim",
        r"..\victim",
        "../victim/marker.txt",
        "docs/../../victim",
        "./../victim",
        "docs/..",
        &long,
    ];
    native(|| {
        for target in hostile {
            let temp = tempfile::tempdir().unwrap();
            let victim = temp.path().join("victim");
            fs::create_dir(&victim).unwrap();
            fs::write(victim.join("marker.txt"), b"untouched").unwrap();
            let items = [
                Folder("docs"),
                File("docs/a.txt", "a"),
                link("link", target),
                // Through the link, had it been created first.
                File("link2/marker.txt", "evil"),
                File("last.txt", "last"),
            ];
            for archive in every_format(temp.path(), &items) {
                // More than Windows records in a link: 7-Zip has no such member.
                if target.len() > 4096 && archive.ends_with("windows.7z") {
                    continue;
                }
                let output = temp.path().join("output");
                let found = left(extract(&archive, &output));
                let causes: Vec<_> = found.into_iter().collect();
                assert_eq!(causes.len(), 1, "{archive:?} {target}: {causes:?}");
                assert!(
                    matches!(causes[0], (MemberLeft::Outside | MemberLeft::Unreadable, 1)),
                    "{archive:?} {target}: {causes:?}"
                );
                assert!(output.join("link").symlink_metadata().is_err());
                assert_eq!(fs::read(output.join("last.txt")).unwrap(), b"last");
                assert_eq!(fs::read(output.join("docs/a.txt")).unwrap(), b"a");
                assert_confined(&output);
                fs::remove_dir_all(&output).unwrap();
            }
            assert_eq!(contents(&victim).len(), 1);
            assert_eq!(fs::read(victim.join("marker.txt")).unwrap(), b"untouched");
        }
    });
}

fn extension(path: &Path) -> &str {
    path.extension().unwrap().to_str().unwrap()
}

pub fn nothing_is_written_through_a_link_nor_over_another_item() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        // Each keeps to the folder alone, but not with the ones before it.
        let items = [
            Folder("real"),
            link("hop", "real"),
            File("hop/through.txt", "written in a folder of that name"),
            link("chain", "hop"),
            link("up", "chain/.."),
            link("real", "docs"),
            File("docs/a.txt", "a"),
            link("docs/a.txt/below", "x"),
        ];
        write_tar(&temp.path().join("a.tar"), &items);
        // A file below another file is refused as before, links or not.
        assert!(extract(&temp.path().join("a.tar"), &temp.path().join("refused")).is_err());
        assert!(!temp.path().join("refused").exists());
        let write = |name: &str, write: &dyn Fn(&Path)| {
            let path = temp.path().join(name);
            write(&path);
            path
        };
        for archive in [
            write("a.tar", &|path| write_tar(path, &items[..7])),
            write("a.tar.gz", &|path| write_tar_gz(path, &items[..7])),
            write("a.7z", &|path| write_seven(path, &items[..7], false, false)),
            write("w.7z", &|path| write_seven(path, &items[..7], true, true)),
            // These writers refuse two members of one name.
            write("a.zip", &|path| write_zip(path, &items[..5])),
            write("a.rar", &|path| write_rar(path, &items[..5], 4)),
        ] {
            let output = temp.path().join("output");
            match extract(&archive, &output) {
                // Two members of one name: some readers refuse the archive, whole.
                Err(error) if FilesNotGiven::from_message(&error).is_none() => {
                    assert!(!output.exists(), "{archive:?} {error}");
                    continue;
                }
                result => {
                    let found = left(result);
                    assert_eq!(found.get(&MemberLeft::Outside), Some(&1), "{archive:?}");
                    assert!(found.contains_key(&MemberLeft::NameTaken), "{archive:?}");
                }
            }
            assert!(output.join("hop").symlink_metadata().unwrap().is_dir());
            // The last of two members of one name: the link that comes after the folder.
            let real = output.join("real").symlink_metadata().unwrap();
            let last = extension(&archive) != "zip" && extension(&archive) != "rar";
            assert_eq!(real.is_symlink(), last, "{archive:?}");
            let held = fs::read_dir(output.join("real")).unwrap();
            let held: Vec<_> = held.map(|entry| entry.unwrap().file_name()).collect();
            let expected: &[&str] = if last { &["a.txt"] } else { &[] };
            assert_eq!(held, expected, "{archive:?}");
            assert_confined(&output);
            fs::remove_dir_all(&output).unwrap();
        }
    });
}

pub fn links_that_stay_inside_are_created_as_the_archive_gives_them() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        let items = [
            // Before what they lead to, and in a folder no member names.
            link("to-file", "docs/a.txt"),
            link("to-folder", "docs"),
            link("only/here/up", "../../docs/a.txt"),
            Folder("docs"),
            File("docs/a.txt", "content"),
            link("docs/beside", "a.txt"),
            link("missing", "nowhere/at all"),
            link("circle", "circle"),
        ];
        for archive in every_format(temp.path(), &items) {
            let output = temp.path().join("output");
            assert_eq!(extract(&archive, &output), Ok(()), "{archive:?}");
            let expected = [
                ("to-file", "-> docs/a.txt"),
                ("to-folder", "-> docs"),
                ("only", "folder"),
                ("only/here", "folder"),
                ("only/here/up", "-> ../../docs/a.txt"),
                ("docs", "folder"),
                ("docs/a.txt", "content"),
                ("docs/beside", "-> a.txt"),
                ("missing", "-> nowhere/at all"),
                ("circle", "-> circle"),
            ];
            let expected: BTreeMap<_, _> = expected
                .map(|(name, content)| (name.to_owned(), content.to_owned()))
                .into();
            assert_eq!(contents(&output), expected, "{archive:?}");
            assert_dated(&archive, &output.join("to-file"));
            assert_dated(&archive, &output.join("missing"));
            // They work, the one to a folder as a folder.
            for through in ["to-file", "to-folder/a.txt", "only/here/up", "docs/beside"] {
                assert_eq!(fs::read(output.join(through)).unwrap(), b"content");
            }
            assert_confined(&output);
            fs::remove_dir_all(&output).unwrap();
        }
    });
}

pub fn hard_links_share_their_file_and_never_reach_outside() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("victim.txt"), b"victim").unwrap();
        let items = [
            Hard("early", "docs/a.txt"),
            File("docs/a.txt", "content"),
            Hard("docs/late", "docs/a.txt"),
            Hard("again", "docs/late"),
            Hard("lost", "nowhere"),
            Hard("one", "two"),
            Hard("two", "one"),
            Hard("folder", "docs"),
        ];
        let outside = [File("a.txt", "a"), Hard("out", "../victim.txt")];
        for (kind, extension) in [(0, "tar"), (4, "rar"), (5, "rar")] {
            let archive = temp.path().join(format!("hard-{kind}.{extension}"));
            let write = |items: &[Item]| match kind {
                0 => write_tar(&archive, items),
                kind => write_rar(&archive, items, kind),
            };
            write(&items);
            let output = temp.path().join("output");
            assert_eq!(
                left(extract(&archive, &output)),
                BTreeMap::from([(MemberLeft::NoOriginal, 4)]),
                "{archive:?}"
            );
            let names: BTreeSet<_> = contents(&output).into_keys().collect();
            let expected = ["again", "docs", "docs/a.txt", "docs/late", "early"];
            assert_eq!(names, expected.map(str::to_owned).into(), "{archive:?}");
            fs::write(output.join("docs/a.txt"), b"changed").unwrap();
            // The archive says a copy, or one file under several names.
            let shared = if kind == 5 { "content" } else { "changed" };
            for name in ["early", "docs/late", "again"] {
                assert_eq!(fs::read_to_string(output.join(name)).unwrap(), shared);
            }
            fs::remove_dir_all(&output).unwrap();
            write(&outside);
            let found = left(extract(&archive, &output));
            assert_eq!(found.values().sum::<usize>(), 1, "{archive:?}");
            assert_eq!(contents(&output).len(), 1);
            fs::remove_dir_all(&output).unwrap();
        }
        assert_eq!(fs::read(temp.path().join("victim.txt")).unwrap(), b"victim");
        if !creates_links(temp.path()) {
            return;
        }
        // Another name of a link is that link, under the rule where it stands.
        let items = [
            Folder("docs"),
            link("docs/up", "../a.txt"),
            File("a.txt", "a"),
            Hard("docs/same", "docs/up"),
            Hard("same", "docs/up"),
        ];
        let archive = temp.path().join("both.tar");
        write_tar(&archive, &items);
        let output = temp.path().join("output");
        let found = left(extract(&archive, &output));
        assert_eq!(found, BTreeMap::from([(MemberLeft::Outside, 1)]));
        assert_eq!(fs::read(output.join("docs/same")).unwrap(), b"a");
        assert!(output.join("same").symlink_metadata().is_err());
    });
}

pub fn a_pipe_is_never_created() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.tar");
        write_tar(&archive, &[Pipe("pipe"), File("a.txt", "a")]);
        let output = temp.path().join("output");
        let found = left(extract(&archive, &output));
        assert_eq!(found, BTreeMap::from([(MemberLeft::Special, 1)]));
        assert_eq!(contents(&output).len(), 1);
    });
}

pub fn an_extraction_stopped_between_two_links_leaves_nothing() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        let items = [
            File("docs/a.txt", "a"),
            Hard("docs/b.txt", "docs/a.txt"),
            link("one", "docs"),
            link("two", "docs/a.txt"),
            link("three", "one"),
        ];
        let archive = temp.path().join("a.tar");
        write_tar(&archive, &items);
        let output = temp.path().join("output");
        for cancelled in [true, false] {
            let op = operation(FileOpType::Extract);
            let flag = op.lock().unwrap().cancel_flag.clone();
            let mut created = 0;
            let result = with_hook_for_tests(
                move |stage, _, _| {
                    if stage == Stage::LinkCreated {
                        created += 1;
                        if created == 2 && cancelled {
                            flag.store(true, Ordering::Relaxed);
                        } else if created == 2 {
                            return Err(std::io::Error::other("stopped"));
                        }
                    }
                    Ok(())
                },
                || {
                    FileOperationManager::perform_extract(
                        &op,
                        vec![archive.clone()],
                        Some(output.clone()),
                    )
                },
            );
            assert!(result.is_err());
            assert!(!output.exists(), "{cancelled} {result:?}");
        }
    });
}

/// What a rebuild would lose is refused by name, and not a byte of the archive changes.
pub fn an_archive_that_would_lose_an_item_is_never_changed() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("out");
        fs::create_dir(&folder).unwrap();
        fs::write(temp.path().join("new.txt"), b"new").unwrap();
        for (name, item) in [
            ("pipe.tar", Pipe("z")),
            ("pipe.tar.gz", Pipe("z")),
            ("empty.tar", link("z", "")),
            ("empty.zip", link("z", "")),
            ("empty.7z", link("z", "")),
        ] {
            let items = [File("a.txt", "a"), link("fine", "a.txt"), item];
            let archive = temp.path().join(name);
            match name.rsplit('.').next().unwrap() {
                "tar" => write_tar(&archive, &items),
                "gz" => write_tar_gz(&archive, &items),
                "zip" => write_zip(&archive, &items),
                _ => write_seven(&archive, &items, false, false),
            }
            let original = fs::read(&archive).unwrap();
            let refused = |what: &str, result: Result<(), String>| {
                let error = result.expect_err(what);
                assert_eq!(
                    ArchiveHoldsLinks::from_message(&error),
                    Some("z"),
                    "{name} {what}: {error}"
                );
                assert!(fs::read(&archive).unwrap() == original, "{name} {what}");
            };
            refused(
                "move out",
                transfer(&[archive.join("a.txt")], &folder, true),
            );
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
            let new = [temp.path().join("new.txt")];
            refused("copy in", transfer(&new, &archive, false));
            refused("move in", transfer(&new, &archive, true));
            assert!(new[0].exists());
            refused("delete", delete(&archive.join("a.txt")));
            refused("rename", rename(&archive, "a.txt", "b.txt"));
            refused("new folder", awkward::add_folder(&archive));
        }
    });
}

/// `items`, then a second member under the name of the first file.
fn write_repeated(path: &Path, items: &[Item]) {
    let again = |name: &'static str| [items, &[File(name, "last")]].concat();
    match path.extension().unwrap().to_str().unwrap() {
        "tar" => write_tar(path, &again("a.txt")),
        "gz" => {
            let tar = path.with_extension("");
            write_tar(&tar, &again("a.txt"));
            let output = fs::File::create(path).unwrap();
            let mut output = flate2::write::GzEncoder::new(output, Default::default());
            std::io::copy(&mut fs::File::open(&tar).unwrap(), &mut output).unwrap();
            output.finish().unwrap();
        }
        "7z" => write_seven(path, &again("a.txt"), false, false),
        // Its writer refuses the name, given afterwards.
        _ => {
            write_zip(path, &again("z.txt"));
            let mut bytes = fs::read(path).unwrap();
            for at in 0..bytes.len() - 5 {
                if bytes[at..].starts_with(b"z.txt") {
                    bytes[at] = b'a';
                }
            }
            fs::write(path, bytes).unwrap();
        }
    }
}

/// Two members of one name: a reader may only give the last, and a rebuild would lose the
/// others. Refused by name, whether the archive holds links or not. What goes out is the last,
/// as GNU tar and 7-Zip leave it.
pub fn an_archive_that_repeats_a_name_is_never_changed() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("out");
        fs::create_dir(&folder).unwrap();
        let new = temp.path().join("new.txt");
        fs::write(&new, b"new").unwrap();
        let plain = [
            File("0.txt", "0"),
            File("a.txt", "first"),
            File("b.txt", "b"),
        ];
        let linked = [&plain[..], &[link("l", "a.txt")]].concat();
        for (kind, items) in [("plain", &plain[..]), ("linked", &linked)] {
            for extension in ["zip", "tar", "7z", "tar.gz"] {
                let archive = temp.path().join(format!("{kind}.{extension}"));
                write_repeated(&archive, items);
                let original = fs::read(&archive).unwrap();
                let refused = |what: &str, result: Result<(), String>| {
                    let error = result.expect_err(what);
                    let what = format!("{archive:?} {what}: {error}");
                    assert_eq!(
                        ArchiveHoldsLinks::from_message(&error),
                        Some("a.txt"),
                        "{what}"
                    );
                    assert!(fs::read(&archive).unwrap() == original, "{what}");
                };
                // The window looks for conflicts first: it goes on to the refusal.
                let text = |path: &Path| path.to_string_lossy().into_owned();
                for (source, target) in [(archive.join("b.txt"), &folder), (new.clone(), &archive)]
                {
                    let found =
                        oxyde_fs::commands::ops::check_conflicts(vec![text(&source)], text(target));
                    assert!(runtime().block_on(found).unwrap().is_empty(), "{archive:?}");
                    refused("move", transfer(&[source], target, true));
                }
                assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
                refused(
                    "copy in",
                    transfer(std::slice::from_ref(&new), &archive, false),
                );
                assert!(new.exists());
                refused("delete", delete(&archive.join("b.txt")));
                refused("delete it", delete(&archive.join("a.txt")));
                refused("rename", rename(&archive, "b.txt", "c.txt"));
                refused("new folder", awkward::add_folder(&archive));
                let output = temp.path().join(format!("{kind}-{extension}-out"));
                left(extract(&archive, &output));
                let copied = temp.path().join(format!("{kind}-{extension}-copied"));
                fs::create_dir(&copied).unwrap();
                let members = ["0.txt", "a.txt", "b.txt"].map(|name| archive.join(name));
                left(transfer(&members, &copied, false));
                for made in [&output, &copied] {
                    let made = contents(made);
                    assert_eq!(made["a.txt"], "last", "{archive:?}");
                    assert_eq!((&*made["0.txt"], &*made["b.txt"]), ("0", "b"));
                }
                // Its conflicts are looked for as well.
                let check = vec![text(&archive.join("a.txt"))];
                let found = oxyde_fs::commands::ops::check_conflicts(check, text(&copied));
                assert_eq!(runtime().block_on(found).unwrap().len(), 1, "{archive:?}");
                // One opened alone is the same.
                let opened = oxyde_archive::commands::archive::extract_archive_file_to(
                    &archive.join("a.txt"),
                    &folder,
                )
                .unwrap()
                .path;
                assert_eq!(fs::read_to_string(&opened).unwrap(), "last", "{archive:?}");
                fs::remove_file(opened).unwrap();
            }
        }
    });
}

/// What is listed is what is extracted.
pub fn a_repeated_name_is_listed_as_its_last_member() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for extension in ["zip", "tar", "7z", "tar.gz"] {
            let archive = temp.path().join(format!("twice.{extension}"));
            write_repeated(&archive, &[File("a.txt", "the first")]);
            let sizes: Vec<_> = listed(&archive, "").iter().map(|it| it.size).collect();
            assert_eq!(sizes, ["last".len() as u64], "{archive:?}");
        }
    });
}

/// `\` separates names on Windows alone: elsewhere it stays in the target it belongs to,
/// unless a disk of Windows would lead out through it.
pub fn a_backslash_in_a_target_is_a_character_outside_windows() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        let items = [
            Folder("d"),
            link("d/win", r"a\b"),
            link("d/up", r"..\x"),
            link("d/out", r"..\..\x"),
        ];
        let expected = |folder: &Path| {
            for (name, target) in [("d/win", r"a\b"), ("d/up", r"..\x")] {
                let made = fs::read_link(folder.join(name)).unwrap();
                assert_eq!(made, Path::new(target), "{folder:?}");
            }
            assert!(fs::symlink_metadata(folder.join("d/out")).is_err());
        };
        for name in ["a.tar", "a.zip", "a.7z"] {
            let archive = temp.path().join(name);
            match name {
                "a.tar" => write_tar(&archive, &items),
                "a.zip" => write_zip(&archive, &items),
                _ => write_seven(&archive, &items, false, false),
            }
            let output = temp.path().join(format!("out-{name}"));
            let outside = BTreeMap::from([(MemberLeft::Outside, 1)]);
            assert_eq!(left(extract(&archive, &output)), outside);
            expected(&output);
            let folder = temp.path().join(format!("moved-{name}"));
            fs::create_dir(&folder).unwrap();
            assert_eq!(left(transfer(&[archive.join("d")], &folder, true)), outside);
            expected(&folder);
            let kept: Vec<_> = listed(&archive, "d")
                .into_iter()
                .map(|it| it.name)
                .collect();
            assert_eq!(kept, ["out"], "{name}");
        }
        // Windows wrote these: they separate names everywhere.
        let items = [File("d/f", "f"), Hard("win", r"d\f")];
        let rar = temp.path().join("w.rar");
        write_rar(&rar, &items, 2);
        let seven = temp.path().join("w.7z");
        write_seven(
            &seven,
            &[File("d/f", "f"), link("win", r"d\f")],
            true,
            false,
        );
        for archive in [rar, seven] {
            let output = temp.path().join("windows");
            extract(&archive, &output).unwrap();
            assert_eq!(fs::read(output.join("win")).unwrap(), b"f", "{archive:?}");
            fs::remove_dir_all(output).unwrap();
        }
    });
}

fn transfer(sources: &[PathBuf], target: &Path, moved: bool) -> Result<(), String> {
    let kind = if moved {
        FileOpType::Move
    } else {
        FileOpType::Copy
    };
    let op = operation(kind);
    op.lock().unwrap().sources = sources.to_vec();
    let target = Some(target.to_path_buf());
    FileOperationManager::perform_copy(&op, sources.to_vec(), target, moved, None)
}

fn delete(path: &Path) -> Result<(), String> {
    let op = operation(FileOpType::Delete);
    FileOperationManager::perform_delete(&op, vec![path.to_path_buf()])
}

fn rename(archive: &Path, from: &str, to: &str) -> Result<(), String> {
    let path = |name: &str| archive.join(name).to_string_lossy().into_owned();
    let renamed =
        io::rename_item_controlled(path(from), path(to), "normal".into(), Default::default());
    let renamed = runtime().block_on(renamed);
    renamed.map(drop).map_err(|error| error.to_string())
}

pub fn links_copied_out_of_an_archive_stay_links() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let creates = creates_links(temp.path());
        let items = [
            Folder("docs"),
            File("docs/a.txt", "a"),
            Hard("docs/same.txt", "docs/a.txt"),
            link("docs/link", "a.txt"),
            link("docs/folder", "../other"),
            link("docs/out", "../../out"),
            File("other/b.txt", "b"),
            link("top", "docs"),
        ];
        for archive in every_format(temp.path(), &items) {
            let folder = temp.path().join("target");
            fs::create_dir(&folder).unwrap();
            let copy = |names: &[&str]| {
                let sources: Vec<_> = names.iter().map(|name| archive.join(name)).collect();
                let result = transfer(&sources, &folder, false);
                let names = result.as_ref().err();
                let names = names.and_then(|error| FilesNotGiven::from_message(error));
                let mut names = names.map(|left| left.names).unwrap_or_default();
                names.sort();
                (left(result), names)
            };
            // Nothing asked for a link: nothing to tell.
            assert_eq!(copy(&["other"]).0, BTreeMap::new());
            let (causes, names) = copy(&["docs", "top"]);
            let mut expected = BTreeMap::from([(MemberLeft::Outside, 1)]);
            if creates {
                assert_eq!(names, ["docs/out"], "{archive:?}");
            } else {
                expected.insert(MemberLeft::RightMissing, 3);
            }
            assert_eq!(causes, expected, "{archive:?}");
            let copied = contents(&folder);
            let get = |name: &str| copied.get(name).map(String::as_str);
            assert_eq!(get("docs/a.txt"), Some("a"));
            assert_eq!(get("other/b.txt"), Some("b"));
            assert_eq!(get("docs/out"), None);
            let hard = holds_hard_links(&archive).then_some("a");
            assert_eq!(get("docs/same.txt"), hard, "{archive:?}");
            for (name, target) in [
                ("docs/link", "-> a.txt"),
                ("docs/folder", "-> ../other"),
                ("top", "-> docs"),
            ] {
                assert_eq!(get(name), creates.then_some(target), "{archive:?} {name}");
            }
            if creates {
                assert_eq!(fs::read(folder.join("top/folder/b.txt")).unwrap(), b"b");
                assert_dated(&archive, &folder.join("top"));
                assert_dated(&archive, &folder.join("docs/link"));
            }
            fs::remove_dir_all(&folder).unwrap();
            fs::create_dir(&folder).unwrap();
            // Alone, it would lead out of its new folder: nothing to copy, and it is said.
            let (causes, names) = copy(&["docs/folder"]);
            assert_eq!(causes, BTreeMap::from([(MemberLeft::Outside, 1)]));
            assert_eq!(names, ["folder"]);
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
            // It meets no item of its name either, as one that goes there does.
            for name in ["folder", "top"] {
                fs::write(folder.join(name), b"here").unwrap();
            }
            let conflicts = |name: &str| {
                let sources = vec![archive.join(name).to_string_lossy().into_owned()];
                let target = folder.to_string_lossy().into_owned();
                let found = oxyde_fs::commands::ops::check_conflicts(sources, target);
                runtime().block_on(found).unwrap()
            };
            assert_eq!(conflicts("docs/folder").len(), 0, "{archive:?}");
            let met = conflicts("top");
            assert_eq!(met.len(), 1, "{archive:?}");
            let shown = &met[0].source;
            assert!(shown.is_symlink && shown.is_dir && shown.size == 0);
            assert!(!met[0].target.is_symlink && met[0].target.size == 4);
            assert_eq!(Path::new(&shown.path), archive.join("top"));
            fs::remove_dir_all(&folder).unwrap();
        }
    });
}

fn listed(archive: &Path, internal: &str) -> Vec<FileEntry> {
    let mut entries =
        archive::list_archive_contents(archive.to_string_lossy().into_owned(), internal.to_owned())
            .unwrap();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    entries
}

pub fn links_are_browsed_and_opened_inside_their_archive() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("cache");
        fs::create_dir(&base).unwrap();
        let items = [
            Folder("docs"),
            File("docs/a.txt", "content"),
            link("docs/loop", "loop"),
            link("folder", "docs"),
            link("file.lnk", "folder/a.txt"),
            link("out", "../secret.txt"),
            Hard("same.txt", "docs/a.txt"),
            Pipe("pipe"),
        ];
        fs::write(temp.path().join("secret.txt"), b"secret").unwrap();
        for archive in every_format(temp.path(), &items) {
            let entries = listed(&archive, "");
            let of = |name: &str| entries.iter().find(|entry| entry.name == name);
            // 7-Zip keeps the targets in the content: read when they are needed.
            let told = !archive.extension().is_some_and(|it| it == "7z");
            for name in ["folder", "file.lnk", "out"] {
                let link = of(name).unwrap();
                assert!(link.is_symlink, "{archive:?} {name}");
                assert_eq!(link.is_dir, told && name == "folder", "{archive:?}");
                assert_eq!(link.is_broken_link, told && name == "out", "{archive:?}");
            }
            if holds_hard_links(&archive) {
                let same = of("same.txt").unwrap();
                assert!(!same.is_symlink && same.size == 7, "{archive:?}");
            }
            // The folder a link leads to, under its own path.
            let through = listed(&archive, "folder");
            assert_eq!(through.len(), 2, "{archive:?}");
            assert_eq!(
                Path::new(&through[0].path),
                archive.join("docs").join("a.txt")
            );
            let properties = |name: &str| {
                io::get_file_properties(archive.join(name).to_string_lossy().into_owned()).unwrap()
            };
            assert_eq!(properties("folder").link_target.as_deref(), Some("docs"));
            assert_eq!(
                properties("out").link_target.as_deref(),
                Some("../secret.txt")
            );
            assert_eq!(properties("docs").size, 7);
            archive::with_archive_cache_base_for_tests(&base, || {
                let open = |name: &str| archive::prepare_archive_file_for_open(&archive.join(name));
                let opened = open("file.lnk").unwrap();
                assert_eq!(opened.file_name().unwrap(), "file.lnk");
                assert_eq!(fs::read(opened).unwrap(), b"content");
                if holds_hard_links(&archive) {
                    assert_eq!(fs::read(open("same.txt").unwrap()).unwrap(), b"content");
                }
                let issue = |name: &str| {
                    let error = open(name).unwrap_err().to_string();
                    ArchiveLinkIssue::from_message(&error)
                        .unwrap_or_else(|| panic!("{archive:?} {name}: {error}"))
                };
                assert_eq!(issue("folder"), ArchiveLinkIssue::Folder);
                assert_eq!(issue("out"), ArchiveLinkIssue::Broken);
                assert_eq!(issue("docs/loop"), ArchiveLinkIssue::Broken);
                if of("pipe").is_some() {
                    assert_eq!(issue("pipe"), ArchiveLinkIssue::Special);
                }
            });
            let export = temp.path().join("export");
            fs::create_dir(&export).unwrap();
            let exported = archive::extract_archive_file_to(&archive.join("file.lnk"), &export)
                .unwrap()
                .path;
            assert_eq!(exported, export.join("file.lnk"));
            assert_eq!(contents(&export).len(), 1);
            assert_eq!(fs::read(exported).unwrap(), b"content");
            assert!(archive::extract_archive_file_to(&archive.join("out"), &export).is_err());
            assert_eq!(contents(&export).len(), 1);
            fs::remove_dir_all(&export).unwrap();
        }
    });
}

/// A set of RAR volumes: its links come with the manifest of its first pass.
pub fn a_split_rar_gives_its_links() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let noise: Vec<u8> = (0..200_000u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        let mut builder =
            rars::Builder::new(rars::ArchiveVersion::Rar50).volume_size(Some(64 * 1024));
        let name = |name: &str| name.as_bytes().to_vec();
        for (link, target) in [("first", "docs/noise.bin"), ("out", "../x")] {
            if builder
                .add_unix_symlink(name(link), name(target), false, None, None)
                .is_err()
            {
                // This writer gives no link in a set.
                return;
            }
        }
        builder
            .add_bytes(name("docs/noise.bin"), noise.clone(), None, None)
            .unwrap();
        let Ok(volumes) = builder.build_volumes(None) else {
            return;
        };
        for (index, bytes) in volumes.iter().enumerate() {
            fs::write(
                temp.path().join(format!("set.part{}.rar", index + 1)),
                bytes,
            )
            .unwrap();
        }
        let archive = temp.path().join("set.part1.rar");
        let entries = listed(&archive, "");
        assert!(entries
            .iter()
            .any(|entry| entry.name == "first" && entry.is_symlink));
        if creates_links(temp.path()) {
            let output = temp.path().join("output");
            let found = left(extract(&archive, &output));
            assert_eq!(found, BTreeMap::from([(MemberLeft::Outside, 1)]));
            assert!(fs::read(output.join("first")).unwrap() == noise);
        }
    });
}

/// The rights an archive gives, under the umask, without what lends those of an owner.
#[cfg(unix)]
pub fn extracted_items_keep_the_permissions_of_the_archive() {
    check_permissions(|archive, target| extract(archive, target).unwrap());
}

#[cfg(unix)]
fn check_permissions(extract: impl Fn(&Path, &Path) + Send + Sync) {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let probe = tempfile::tempdir().unwrap();
    fs::write(probe.path().join("probe"), b"").unwrap();
    let umask = 0o666 & !mode(probe.path().join("probe"));
    let items = [
        ("run.sh", 0o755),
        ("private", 0o600),
        ("set", 0o6755),
        ("read-only", 0o444),
        ("closed", 0o000),
        ("ro/inside", 0o644),
        ("shut/inside", 0o000),
    ];
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let tar_path = temp.path().join("a.tar");
        let mut tar = tar::Builder::new(fs::File::create(&tar_path).unwrap());
        let zip_path = temp.path().join("a.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        // The folders come first, closed to writing before their content.
        for (name, mode) in [("ro", 0o1555), ("shut", 0)] {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(EntryType::Directory);
            header.set_mode(mode);
            header.set_size(0);
            tar.append_data(&mut header, name, &b""[..]).unwrap();
        }
        zip.add_directory("ro", options.unix_permissions(0o555))
            .unwrap();
        for (name, mode) in items {
            let mut header = tar::Header::new_gnu();
            header.set_mode(mode);
            header.set_size(1);
            tar.append_data(&mut header, name, &b"x"[..]).unwrap();
            zip.start_file(name, options.unix_permissions(mode))
                .unwrap();
            zip.write_all(b"x").unwrap();
        }
        tar.into_inner().unwrap();
        zip.finish().unwrap();
        for archive in [tar_path, zip_path] {
            let output = temp.path().join("output");
            extract(&archive, &output);
            assert_eq!(mode(output.join("ro")), 0o555 & !umask, "{archive:?}");
            if archive.extension().is_some_and(|it| it == "tar") {
                assert_eq!(mode(output.join("shut")), 0);
            }
            // Opened again before looking inside and removing them.
            for name in ["ro", "shut"] {
                fs::set_permissions(output.join(name), fs::Permissions::from_mode(0o755)).unwrap();
            }
            for (name, given) in items {
                // A ZIP cannot tell no permission at all from permissions left out.
                if given == 0 && archive.extension().is_some_and(|it| it == "zip") {
                    continue;
                }
                let expected = given & 0o777 & !umask;
                assert_eq!(mode(output.join(name)), expected, "{archive:?} {name}");
            }
            fs::remove_dir_all(&output).unwrap();
        }
    });
}
