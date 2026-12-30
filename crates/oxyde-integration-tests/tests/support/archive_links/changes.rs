//! Changes of archives that hold links: every member that was not asked for stays as it was,
//! and a link goes in or out as a link.
use super::*;
use oxyde_fs::systems::file_ops::FileOperation;
use std::sync::{Arc, Mutex};

/// A member as an independent reader sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Member {
    /// `f`, `d`, `l`, or `h` for another name of a file.
    kind: char,
    /// The content or the target.
    data: String,
    mode: Option<u32>,
    modified: Option<u64>,
}

fn members(archive: &Path) -> BTreeMap<String, Member> {
    let name = archive.file_name().unwrap().to_str().unwrap();
    let mut found = BTreeMap::new();
    let mut add = |name: String, kind, data: Vec<u8>, mode, modified| {
        let member = Member {
            kind,
            data: String::from_utf8_lossy(&data).into_owned(),
            mode,
            modified,
        };
        let name = name.trim_end_matches('/').to_owned();
        assert!(found.insert(name, member).is_none());
    };
    let read = |from: &mut dyn std::io::Read| {
        let mut data = Vec::new();
        from.read_to_end(&mut data).unwrap();
        data
    };
    if name.contains(".tar") {
        let file = fs::File::open(archive).unwrap();
        let bytes = match name.ends_with(".gz") {
            true => read(&mut flate2::read::MultiGzDecoder::new(file)),
            false => read(&mut { file }),
        };
        for entry in tar::Archive::new(&bytes[..]).entries().unwrap() {
            let mut entry = entry.unwrap();
            let path = String::from_utf8(entry.path_bytes().into_owned()).unwrap();
            let kind = match entry.header().entry_type() {
                EntryType::Directory => 'd',
                EntryType::Symlink => 'l',
                EntryType::Link => 'h',
                _ => 'f',
            };
            let data = match kind {
                'l' | 'h' => entry.link_name_bytes().unwrap().into_owned(),
                _ => read(&mut entry),
            };
            let mode = Some(entry.header().mode().unwrap() & 0o7777);
            let modified = Some(entry.header().mtime().unwrap());
            add(path, kind, data, mode, modified);
        }
    } else if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(fs::File::open(archive).unwrap()).unwrap();
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).unwrap();
            let (folder, link, mode) = (entry.is_dir(), entry.is_symlink(), entry.unix_mode());
            // `unix_mode` hides the special bits.
            let mode = mode.map(|_| entry.external_attributes() >> 16);
            let data = read(&mut entry);
            // The data of a Windows link, from a 7z that 7-Zip wrote there.
            let link = link || data.starts_with(&0xA000_000Cu32.to_le_bytes());
            let kind = match (folder, link) {
                (true, _) => 'd',
                (_, true) => 'l',
                _ => 'f',
            };
            let name = entry.name().unwrap().into_owned();
            add(name, kind, data, mode, None);
        }
    } else {
        let password = sevenz_rust2::Password::empty();
        let mut reader = sevenz_rust2::ArchiveReader::open(archive, password).unwrap();
        let entries = reader.for_each_entries(|entry, reader| {
            let attributes = entry.windows_attributes;
            let mode = (attributes & 0x8000 != 0).then_some(attributes >> 16);
            let link = attributes & 0x400 != 0 || mode.is_some_and(|it| it & 0o170000 == 0o120000);
            let kind = match (entry.is_directory, link) {
                (true, _) => 'd',
                (_, true) => 'l',
                _ => 'f',
            };
            add(entry.name.clone(), kind, read(reader), mode, None);
            Ok(true)
        });
        entries.unwrap();
    }
    found
}

/// Links of every kind, those Oxyde would not extract included, and files with permissions.
fn items() -> Vec<Item> {
    vec![
        Folder("bin"),
        File("bin/run", "program"),
        link("bin/link", "run"),
        link("bin/up", "../docs/a.txt"),
        Hard("bin/same", "bin/run"),
        File("docs/a.txt", "a"),
        link("docs/out", "../../../etc/passwd"),
        link("docs/root", "/etc/passwd"),
        link("docs/drive", r"C:\Windows"),
        link("docs/long", &format!("{}a.txt", "./".repeat(90))),
        link("docs/folder", "../bin/"),
        link("nothing", "missing"),
    ]
}

/// The formats Oxyde writes, `bin/run` being a program with `0o2750` where they tell it.
fn archives(folder: &Path) -> Vec<PathBuf> {
    let items = items();
    let path = |name: &str| folder.join(name);
    let mut bytes = tar_bytes(&items);
    let at = bytes
        .chunks(512)
        .position(|block| block.starts_with(b"bin/run\0"))
        .unwrap();
    let block = &mut bytes[at * 512..at * 512 + 512];
    let mut header = tar::Header::new_gnu();
    header.as_mut_bytes().copy_from_slice(block);
    header.set_mode(0o2750);
    header.set_cksum();
    block.copy_from_slice(header.as_bytes());
    fs::write(path("a.tar"), &bytes).unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&bytes).unwrap();
    fs::write(path("b.tar.gz"), gz.finish().unwrap()).unwrap();
    let mut zip = zip::ZipWriter::new(fs::File::create(path("c.zip")).unwrap());
    let options = zip::write::SimpleFileOptions::default().system(zip::System::Unix);
    for item in &items {
        match item {
            Folder(name) => zip.add_directory(*name, options).unwrap(),
            File(name, data) => {
                let mode = if *name == "bin/run" { 0o2750 } else { 0o640 };
                let options = options.external_attributes((0o100000 | mode) << 16);
                zip.start_file(*name, options).unwrap();
                zip.write_all(data.as_bytes()).unwrap();
            }
            Link(name, target) => zip.add_symlink(*name, target.as_str(), options).unwrap(),
            Hard(..) | Pipe(_) => {}
        }
    }
    zip.finish().unwrap();
    write_seven(&path("d.7z"), &items, false, true);
    write_seven(&path("e.7z"), &items, true, false);
    ["a.tar", "b.tar.gz", "c.zip", "d.7z", "e.7z"]
        .map(path)
        .to_vec()
}

/// `members` once those of the folder or the file `from` are at `to`.
fn renamed(members: &BTreeMap<String, Member>, from: &str, to: &str) -> BTreeMap<String, Member> {
    let rename = |name: &str| match name.strip_prefix(from) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{to}{rest}"),
        _ => name.to_owned(),
    };
    members
        .iter()
        .map(|(name, member)| {
            let mut member = member.clone();
            if member.kind == 'h' {
                member.data = rename(&member.data);
            }
            (rename(name), member)
        })
        .collect()
}

/// Checks that `archive` holds `expected`, but for the names of `new`, which it must hold too.
fn assert_holds(archive: &Path, expected: &BTreeMap<String, Member>, new: &[&str], what: &str) {
    let mut found = members(archive);
    for name in new {
        assert!(found.remove(*name).is_some(), "{archive:?} {what}: {name}");
    }
    // The names of one file count from the first in the archive, which a change may turn.
    let same = |members: &BTreeMap<String, Member>| -> BTreeMap<String, Member> {
        let of = |member: &Member| match member.kind {
            'h' => members[&member.data].clone(),
            _ => member.clone(),
        };
        let items = members.iter();
        items
            .map(|(name, member)| (name.clone(), of(member)))
            .collect()
    };
    let count = |members: &BTreeMap<String, Member>| {
        members.values().filter(|member| member.kind == 'h').count()
    };
    assert_eq!(same(&found), same(expected), "{archive:?} {what}");
    assert_eq!(count(&found), count(expected), "{archive:?} {what}");
}

pub fn a_change_keeps_every_other_member_as_it_was() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("new.txt"), b"new").unwrap();
        for archive in archives(temp.path()) {
            let original = members(&archive);
            // What a rebuild writes for the folders the archive only implied.
            awkward::add_folder(&archive).unwrap();
            let implied = !original.contains_key("docs");
            let new: &[&str] = if implied { &["new", "docs"] } else { &["new"] };
            assert_holds(&archive, &original, new, "new folder");
            delete(&archive.join("new")).unwrap();
            let before = members(&archive);
            assert_holds(&archive, &original, &new[1..], "delete the folder");

            transfer(&[temp.path().join("new.txt")], &archive, false).unwrap();
            assert_holds(&archive, &before, &["new.txt"], "add");
            delete(&archive.join("new.txt")).unwrap();
            assert_holds(&archive, &before, &[], "delete a file");

            rename(&archive, "bin", "tools").unwrap();
            let moved = renamed(&before, "bin", "tools");
            assert_holds(&archive, &moved, &[], "rename");
            rename(&archive, "tools/link", "tools/other").unwrap();
            let moved = renamed(&moved, "tools/link", "tools/other");
            assert_holds(&archive, &moved, &[], "rename a link");

            transfer(&[archive.join("tools")], &archive.join("docs"), true).unwrap();
            let moved = renamed(&moved, "tools", "docs/tools");
            assert_holds(&archive, &moved, &[], "move inside");

            // Shown through a link, a folder takes what is put there.
            transfer(
                &[temp.path().join("new.txt")],
                &archive.join("docs/folder"),
                false,
            )
            .unwrap_err();
            assert_holds(&archive, &moved, &[], "copy through a broken link");
            transfer(&[archive.join("docs/tools")], &archive, true).unwrap();
            rename(&archive, "tools", "bin").unwrap();
            let through = archive.join("docs/folder");
            transfer(&[temp.path().join("new.txt")], &through, false).unwrap();
            assert_eq!(members(&archive)["bin/new.txt"].data, "new");
            delete(&through.join("new.txt")).unwrap();
            let moved = renamed(&moved, "docs/tools", "bin");
            assert_holds(&archive, &moved, &[], "copy through a link");

            delete(&archive.join("docs/out")).unwrap();
            let mut fewer = moved.clone();
            fewer.remove("docs/out");
            assert_holds(&archive, &fewer, &[], "delete a link");
        }
    });
}

/// A copy inside an archive, or into another, carries links that no extraction would create.
pub fn members_go_from_an_archive_to_another_as_they_are() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let sources = archives(temp.path());
        for source in &sources {
            for target in ["to.tar", "to.zip", "to.7z"] {
                let target = temp.path().join(target);
                let base = [File("keep.txt", "keep"), link("kept", "../keep")];
                match target.extension().unwrap().to_str().unwrap() {
                    "tar" => write_tar(&target, &base),
                    "zip" => write_zip(&target, &base),
                    _ => write_seven(&target, &base, false, false),
                }
                let before = members(source);
                transfer(&[source.join("docs"), source.join("bin")], &target, false).unwrap();
                assert_eq!(members(source), before);
                let found = members(&target);
                assert_eq!(found["kept"].data, "../keep");
                for (name, member) in &before {
                    if name == "nothing" {
                        continue;
                    }
                    let to = &found[name];
                    let windows = member.kind == 'l' && member.data.contains('\0');
                    if member.kind == 'h' {
                        let kept = to.kind == 'h' || to.data == "program";
                        assert!(kept, "{source:?} {target:?} {name}");
                    } else if !windows {
                        let of = |it: &Member| (it.kind, it.data.clone());
                        assert_eq!(of(to), of(member), "{source:?} {target:?} {name}");
                    } else {
                        assert_eq!(to.kind, 'l', "{source:?} {target:?} {name}");
                    }
                    let mode = |it: &Member| it.mode.map(|mode| mode & 0o777);
                    if name == "bin/run" && mode(member).is_some() {
                        assert_eq!(mode(to), mode(member), "{source:?} {target:?}");
                    }
                }
            }
        }
        // Moved: the source loses what the other archive has, and nothing else.
        let source = &sources[0];
        let target = temp.path().join("to.zip");
        write_zip(&target, &[File("keep.txt", "keep")]);
        let before = members(source);
        transfer(
            &[source.join("docs"), source.join("nothing")],
            &target,
            true,
        )
        .unwrap();
        let left: Vec<_> = members(source).into_keys().collect();
        assert_eq!(left, ["bin", "bin/link", "bin/run", "bin/same", "bin/up"]);
        let found = members(&target);
        assert_eq!(found["docs/out"].data, before["docs/out"].data);
        assert_eq!(found["nothing"].data, "missing");
    });
}

/// A link leaves an archive only when the new one is in place; one that may not be created
/// stays in the archive, with the folder that holds it.
pub fn links_moved_out_of_an_archive_leave_it_once_created() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let creates = creates_links(temp.path());
        for archive in archives(temp.path()) {
            let folder = temp.path().join("target");
            fs::create_dir(&folder).unwrap();
            let before = members(&archive);
            let sources = [archive.join("bin"), archive.join("docs")];
            let causes = left(transfer(&sources, &folder, true));
            let outside = causes[&MemberLeft::Outside];
            let windows = archive.ends_with("e.7z");
            // On Windows nothing leads through a name that holds a separator.
            assert!(
                outside == 3 || (windows && outside >= 2),
                "{archive:?} {causes:?}"
            );
            let found = contents(&folder);
            let kept = members(&archive);
            for (name, member) in &before {
                let moved = found.get(name);
                let there = kept.get(name);
                assert!(
                    moved.is_some() != there.is_some() || member.kind == 'd',
                    "{archive:?} {name}: {moved:?} {there:?}"
                );
                if member.kind == 'l' {
                    assert!(there.is_none_or(|it| it == member), "{archive:?} {name}");
                    let inside =
                        ["bin/link", "bin/up", "docs/folder", "docs/long"].contains(&name.as_str());
                    assert_eq!(moved.is_some(), inside && creates, "{archive:?} {name}");
                }
            }
            assert_eq!(found["bin/run"], "program");
            assert!(kept.contains_key("nothing") && kept.contains_key("docs"));
            assert_eq!(kept.contains_key("bin"), !creates);
            fs::remove_dir_all(&folder).unwrap();
        }
    });
}

#[cfg(unix)]
fn make_link(target: &str, path: &Path) {
    std::os::unix::fs::symlink(target, path).unwrap();
}
#[cfg(windows)]
fn make_link(target: &str, path: &Path) {
    std::os::windows::fs::symlink_file(target.replace('/', "\\"), path).unwrap();
}

/// A folder of the disk whose links lead inside, outside and nowhere.
fn linked_folder(root: &Path) -> PathBuf {
    let folder = root.join("folder");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("a.txt"), b"a").unwrap();
    fs::create_dir(folder.join("deep")).unwrap();
    make_link("../a.txt", &folder.join("deep/up"));
    make_link("missing", &folder.join("nothing"));
    make_link("../../outside", &folder.join("out"));
    folder
}

const LINKS: [(&str, &str); 3] = [
    ("folder/deep/up", "../a.txt"),
    ("folder/nothing", "missing"),
    ("folder/out", "../../outside"),
];

pub fn links_are_compressed_as_links() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        let folder = linked_folder(temp.path());
        for name in ["a.tar", "a.tar.gz", "a.zip", "a.7z"] {
            let archive = temp.path().join(name);
            let op = operation(FileOpType::Compress);
            FileOperationManager::perform_compress(
                &op,
                vec![folder.clone()],
                Some(archive.clone()),
            )
            .unwrap();
            let found = members(&archive);
            for (path, target) in LINKS {
                assert_eq!(found[path].kind, 'l', "{name} {path}");
                assert_eq!(found[path].data, target, "{name} {path}");
            }
            assert_eq!(found["folder/a.txt"].data, "a");
            // As the archive tells them: what leads out is not created again.
            let output = temp.path().join(format!("out-{name}"));
            let causes = left(extract(&archive, &output));
            assert_eq!(causes, BTreeMap::from([(MemberLeft::Outside, 1)]), "{name}");
            assert_eq!(fs::read(output.join("folder/deep/up")).unwrap(), b"a");
        }
    });
}

pub fn links_go_into_an_archive_and_leave_their_folder_once_there() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        for archive in archives(temp.path()) {
            let before = members(&archive);
            let folder = linked_folder(temp.path());
            transfer(std::slice::from_ref(&folder), &archive, false).unwrap();
            let check = || {
                let mut found = members(&archive);
                for (path, target) in LINKS {
                    let link = found.remove(path).unwrap();
                    assert_eq!(
                        (link.kind, link.data.as_str()),
                        ('l', target),
                        "{archive:?}"
                    );
                }
                assert_eq!(found["folder/a.txt"].data, "a");
                assert_eq!(found["docs/out"], before["docs/out"]);
            };
            check();
            assert_eq!(contents(&folder).len(), 5);
            delete(&archive.join("folder")).unwrap();

            // Moved: the one no extraction would create stays, with its folder alone.
            let causes = left(transfer(std::slice::from_ref(&folder), &archive, true));
            assert_eq!(causes, BTreeMap::from([(MemberLeft::NoReturn, 1)]));
            let mut found = members(&archive);
            for (path, target) in &LINKS[..2] {
                assert_eq!(found.remove(*path).unwrap().data, *target, "{archive:?}");
            }
            assert_eq!(found["folder/a.txt"].data, "a");
            assert!(!found.contains_key("folder/out"), "{archive:?}");
            let stays: Vec<_> = contents(&folder).into_keys().collect();
            assert_eq!(stays, ["out"], "{archive:?}");
            fs::remove_dir_all(&folder).unwrap();
        }
    });
}

/// What an extraction would leave out does not leave the disk: the links to a full path, those
/// of pnpm among them, and those that lead out of the archive from their place there.
pub fn a_link_that_could_not_come_back_is_not_moved_into_an_archive() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if cfg!(unix) && !creates_links(temp.path()) {
            return;
        }
        for name in ["a.zip", "a.tar", "a.7z"] {
            let archive = temp.path().join(name);
            match name {
                "a.zip" => write_zip(&archive, &[File("in/keep.txt", "keep")]),
                "a.tar" => write_tar(&archive, &[File("in/keep.txt", "keep")]),
                _ => write_seven(&archive, &[File("in/keep.txt", "keep")], false, false),
            }
            let folder = temp.path().join("modules");
            fs::create_dir_all(folder.join("store/pkg")).unwrap();
            fs::write(folder.join("store/pkg/file"), b"file").unwrap();
            full_link(&folder.join("store").join("pkg"), &folder.join("pkg"));
            let moved = |source: &Path, target: &Path| {
                let causes = left(transfer(&[source.to_path_buf()], target, true));
                assert_eq!(
                    causes,
                    BTreeMap::from([(MemberLeft::NoReturn, 1)]),
                    "{name}"
                );
            };
            // Chosen alone, then with its folder.
            moved(&folder.join("pkg"), &archive);
            let found = members(&archive);
            assert_eq!(found["in/keep.txt"].data, "keep");
            assert!(!found.contains_key("pkg"), "{name}");
            assert!(fs::symlink_metadata(folder.join("pkg")).is_ok());
            moved(&folder, &archive);
            let found = members(&archive);
            assert_eq!(found["modules/store/pkg/file"].data, "file");
            assert!(!found.contains_key("modules/pkg"), "{name}");
            let stays = fs::read_dir(&folder).unwrap();
            let stays: Vec<_> = stays.map(|it| it.unwrap().file_name()).collect();
            assert_eq!(stays, ["pkg"], "{name}");
            // Back in its place, the folder leads where it did.
            transfer(&[archive.join("modules/store")], &folder, false).unwrap();
            assert_eq!(fs::read(folder.join("pkg/file")).unwrap(), b"file");
            // A copy stores it.
            transfer(std::slice::from_ref(&folder), &archive.join("in"), false).unwrap();
            assert_eq!(members(&archive)["in/modules/pkg"].kind, 'l');
            fs::remove_dir_all(folder.join("store")).unwrap();
            remove_full_link(&folder.join("pkg"));
            // Out of the archive from its root, not from a folder of it.
            if creates_links(temp.path()) {
                make_link("../keep.txt", &folder.join("up"));
                make_link("../../x", &folder.join("far"));
                moved(&folder.join("far"), &archive.join("in"));
                transfer(&[folder.join("up")], &archive.join("in"), true).unwrap();
                assert!(members(&archive).contains_key("in/up"));
                fs::remove_file(folder.join("far")).unwrap();
            }
            fs::remove_dir_all(&folder).unwrap();
        }
    });
}

/// Emptied by a move, an archive is written again whatever stays in another.
pub fn an_archive_emptied_by_a_move_is_written_again() {
    use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        for name in ["a.zip", "a.tar", "a.tar.gz", "a.7z", "locked.7z"] {
            let emptied = temp.path().join(name);
            let items = [File("a.txt", "a")];
            match name {
                "a.zip" => write_zip(&emptied, &items),
                "a.tar" => write_tar(&emptied, &items),
                "a.tar.gz" => write_tar_gz(&emptied, &items),
                "a.7z" => write_seven(&emptied, &items, false, false),
                _ => {
                    let source = temp.path().join("source");
                    fs::create_dir(&source).unwrap();
                    fs::write(source.join("a.txt"), "a").unwrap();
                    let password = "secret".into();
                    sevenz_rust2::compress_to_path_encrypted(&source, &emptied, password).unwrap();
                    remember(&emptied, ArchiveSecret::new("secret".into()).unwrap());
                }
            }
            let other = temp.path().join("other.tar");
            write_tar(
                &other,
                &[File("b.txt", "b"), link("out", "../../elsewhere")],
            );
            let folder = temp.path().join(format!("from-{name}"));
            fs::create_dir(&folder).unwrap();
            let sources = [
                emptied.join("a.txt"),
                other.join("b.txt"),
                other.join("out"),
            ];
            let causes = left(transfer(&sources, &folder, true));
            assert_eq!(causes, BTreeMap::from([(MemberLeft::Outside, 1)]));
            let found = contents(&folder);
            assert_eq!((&*found["a.txt"], &*found["b.txt"]), ("a", "b"));
            assert!(listed(&emptied, "").is_empty(), "still in {emptied:?}");
            let kept = members(&other);
            assert!(!kept.contains_key("b.txt") && kept.contains_key("out"));
            forget(&emptied);
        }
    });
}

/// The user chose to skip it when asked about its name: nothing is told.
pub fn a_skipped_link_is_not_told_as_left() {
    use oxyde_core::models::file_entry::ConflictAction;
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        write_zip(&archive, &[File("pkg", "there"), File("b.txt", "old")]);
        let folder = temp.path().join("folder");
        fs::create_dir_all(folder.join("store")).unwrap();
        fs::write(folder.join("b.txt"), "new").unwrap();
        full_link(&folder.join("store"), &folder.join("pkg"));
        let sources = ["pkg", "b.txt"].map(|name| folder.join(name)).to_vec();
        let answers = [ConflictAction::Skip, ConflictAction::Replace];
        let answers = sources
            .iter()
            .map(|path| path.to_str().unwrap().to_owned())
            .zip(answers)
            .collect();
        let op = operation(FileOpType::Move);
        op.lock().unwrap().sources = sources.clone();
        let target = Some(archive.clone());
        let done = FileOperationManager::perform_copy(&op, sources, target, true, Some(answers));
        assert_eq!(left(done), BTreeMap::new());
        let found = members(&archive);
        assert_eq!(
            (&*found["pkg"].data, &*found["b.txt"].data),
            ("there", "new")
        );
        assert!(fs::symlink_metadata(folder.join("pkg")).is_ok());
        assert!(!folder.join("b.txt").exists());
        remove_full_link(&folder.join("pkg"));
    });
}

/// A link to a full path, which needs no right: a junction on Windows.
fn full_link(target: &Path, path: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, path).unwrap();
    #[cfg(windows)]
    junction(path, target);
}
fn remove_full_link(path: &Path) {
    #[cfg(unix)]
    fs::remove_file(path).unwrap();
    #[cfg(windows)]
    fs::remove_dir(path).unwrap();
}

/// More targets than Oxyde would read back: told by their limit, before the archive exists.
pub fn too_many_targets_are_refused_by_their_limit() {
    use oxyde_core::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        let folder = temp.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let target = "./".repeat(1_597) + "a.txt";
        const LIMIT: usize = 16 * 1024 * 1024;
        for index in 0..=LIMIT / target.len() {
            make_link(&target, &folder.join(index.to_string()));
        }
        for name in ["a.zip", "a.tar", "a.7z"] {
            let archive = temp.path().join(name);
            let steps = std::rc::Rc::new(std::cell::Cell::new(0));
            let met = steps.clone();
            let result = with_hook_for_tests(
                move |_, _, _| {
                    met.set(met.get() + 1);
                    Ok(())
                },
                || {
                    let op = operation(FileOpType::Compress);
                    let sources = vec![folder.clone()];
                    FileOperationManager::perform_compress(&op, sources, Some(archive.clone()))
                },
            );
            let error = result.unwrap_err();
            let failure = ArchiveLimitFailure::from_message(&error).expect(&error);
            assert_eq!(failure.kind, ArchiveLimitKind::LinkTargets, "{name}");
            assert_eq!(failure.limit, LIMIT as u64);
            assert!(
                !archive.exists() && steps.get() == 0,
                "{name} {}",
                steps.get()
            );
        }
    });
}

/// Failing or cancelled at each of its steps in turn, a change leaves the archive and what was
/// to go into it, unless both hold it. It ends well once no step is left to stop.
pub fn a_change_stopped_at_any_step_leaves_the_archive_as_it_was() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        // Links that all go: with one that stays, the change ends with a report.
        let linked_folder = |root: &Path| {
            let folder = linked_folder(root);
            fs::remove_file(folder.join("out")).unwrap();
            folder
        };
        let folder = linked_folder(temp.path());
        let target = temp.path().join("target");
        fs::create_dir(&target).unwrap();
        // The others have the same steps, 7z many more of them.
        let mut archives = archives(temp.path());
        archives.retain(|it| it.ends_with("a.tar") || it.ends_with("c.zip"));
        for archive in archives {
            let original = fs::read(&archive).unwrap();
            let into = vec![folder.clone()];
            let out = vec![archive.join("bin"), archive.join("nothing")];
            for (sources, to) in [(into, &archive), (out, &target)] {
                for cancelled in [false, true] {
                    let mut last = 0;
                    loop {
                        last += 1;
                        assert!(last < 500, "{archive:?}");
                        let op = operation(FileOpType::Move);
                        op.lock().unwrap().sources = sources.clone();
                        let flag = op.lock().unwrap().cancel_flag.clone();
                        let (sources, to) = (sources.clone(), Some(to.clone()));
                        let steps = std::rc::Rc::new(std::cell::Cell::new(0));
                        let met = steps.clone();
                        let result = with_hook_for_tests(
                            move |stage, _, _| {
                                // Published then: the change is done, only its backup is left.
                                if stage == Stage::BeforeBackupRemoval {
                                    return Ok(());
                                }
                                met.set(met.get() + 1);
                                if met.get() == last && cancelled {
                                    flag.store(true, Ordering::Relaxed);
                                } else if met.get() == last {
                                    return Err(std::io::Error::other("stopped"));
                                }
                                Ok(())
                            },
                            || FileOperationManager::perform_copy(&op, sources, to, true, None),
                        );
                        let what = format!("{archive:?} {cancelled} {last} {result:?}");
                        if result.is_ok() {
                            assert!(fs::read(&archive).unwrap() != original, "{what}");
                            break;
                        }
                        assert!(steps.get() >= last, "{what}");
                        assert_eq!(contents(&folder).len(), 4, "{what}");
                        // Cancelled once the archive was published: the sources stay as well.
                        if fs::read(&archive).unwrap() != original {
                            assert!(cancelled && last > 3, "{what}");
                            let found = members(&archive);
                            assert!(LINKS[..2].iter().all(|(path, _)| found[*path].kind == 'l'));
                            fs::write(&archive, &original).unwrap();
                        }
                        fs::remove_dir_all(&target).unwrap();
                        fs::create_dir(&target).unwrap();
                    }
                    assert!(last > 3, "{archive:?} {last}");
                    fs::write(&archive, &original).unwrap();
                    fs::remove_dir_all(&target).unwrap();
                    fs::create_dir(&target).unwrap();
                    if !folder.exists() {
                        linked_folder(temp.path());
                    }
                }
            }
            let names = fs::read_dir(temp.path()).unwrap();
            assert_eq!(names.count(), 7, "{archive:?}: something is left behind");
        }
    });
}

/// The answers to conflicts, one of the items being a link.
pub fn a_link_replaces_and_is_replaced_in_an_archive() {
    native(|| {
        use oxyde_core::models::file_entry::ConflictAction;
        let temp = tempfile::tempdir().unwrap();
        if !creates_links(temp.path()) {
            return;
        }
        let run = |source: PathBuf, target: &Path, action| {
            let op: Arc<Mutex<FileOperation>> = operation(FileOpType::Copy);
            let key = source.to_string_lossy().into_owned();
            let answers = std::collections::HashMap::from([(key, action)]);
            let target = Some(target.to_path_buf());
            FileOperationManager::perform_copy(&op, vec![source], target, false, Some(answers))
        };
        let disk = temp.path().join("disk");
        fs::create_dir(&disk).unwrap();
        for archive in archives(temp.path()) {
            // A file of the disk over a link of the archive, whose target nothing touches.
            fs::write(disk.join("nothing"), b"file").unwrap();
            run(disk.join("nothing"), &archive, ConflictAction::Replace).unwrap();
            let found = members(&archive);
            assert_eq!(
                (found["nothing"].kind, &*found["nothing"].data),
                ('f', "file")
            );
            // A link of the disk over that file, then beside it.
            fs::remove_file(disk.join("nothing")).unwrap();
            make_link("else", &disk.join("nothing"));
            run(disk.join("nothing"), &archive, ConflictAction::Replace).unwrap();
            let found = members(&archive);
            assert_eq!(
                (found["nothing"].kind, &*found["nothing"].data),
                ('l', "else")
            );
            run(disk.join("nothing"), &archive, ConflictAction::KeepBoth).unwrap();
            let links = members(&archive);
            let links = links.values().filter(|it| it.data == "else").count();
            assert_eq!(links, 2, "{archive:?}");
            run(disk.join("nothing"), &archive, ConflictAction::Skip).unwrap();
            // A link of the archive over a file of the disk.
            fs::remove_file(disk.join("nothing")).unwrap();
            fs::write(disk.join("nothing"), b"file").unwrap();
            run(archive.join("nothing"), &disk, ConflictAction::Skip).unwrap();
            assert_eq!(contents(&disk)["nothing"], "file");
            run(archive.join("nothing"), &disk, ConflictAction::Replace).unwrap();
            assert_eq!(contents(&disk)["nothing"], "-> else");
            fs::remove_file(disk.join("nothing")).unwrap();
        }
    });
}

/// Makes at `path` a link that no archive can store.
#[cfg(unix)]
fn make_unstorable(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let target = std::ffi::OsStr::from_bytes(b"caf\xe9");
    std::os::unix::fs::symlink(target, path).unwrap();
}
/// A mounted volume: a junction that names it rather than a folder.
#[cfg(windows)]
fn make_unstorable(path: &Path) {
    let mut command = std::process::Command::new("mountvol");
    let drive = std::env::var("SystemDrive").unwrap() + r"\";
    let volume = command.args([&drive, "/L"]).output().unwrap().stdout;
    let volume = String::from_utf8(volume).unwrap();
    junction(path, Path::new(volume.trim()));
}
#[cfg(windows)]
fn junction(path: &Path, target: &Path) {
    let mut command = std::process::Command::new("cmd");
    let made = command.args(["/C", "mklink", "/J"]).arg(path).arg(target);
    assert!(made.output().unwrap().status.success());
}

pub fn a_link_no_archive_can_store_is_named_before_anything() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("folder");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.txt"), b"a").unwrap();
        make_unstorable(&folder.join("link"));
        let link = folder.join("link").to_string_lossy().into_owned();
        let refused = |result: Result<(), String>| {
            let error = result.unwrap_err();
            let named = oxyde_core::models::error::ArchiveLinkRefusal::from_message(&error);
            assert_eq!(named, Some(link.as_str()), "{error}");
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        };
        for name in ["new.zip", "new.tar.gz"] {
            let archive = temp.path().join(name);
            let op = operation(FileOpType::Compress);
            let sources = vec![folder.clone()];
            refused(FileOperationManager::perform_compress(
                &op,
                sources,
                Some(archive.clone()),
            ));
            assert!(!archive.exists());
        }
        let archive = temp.path().join("old.zip");
        write_zip(&archive, &[File("keep.txt", "keep")]);
        let original = fs::read(&archive).unwrap();
        for moved in [false, true] {
            refused(transfer(std::slice::from_ref(&folder), &archive, moved));
            assert!(fs::read(&archive).unwrap() == original);
        }
    });
}

/// A junction only knows an absolute target: a compression keeps it, and it stays there.
#[cfg(windows)]
pub fn a_junction_is_stored_with_the_folder_it_leads_to() {
    native(|| {
        let temp = tempfile::tempdir().unwrap();
        let (folder, outside) = (temp.path().join("folder"), temp.path().join("outside"));
        for folder in [&folder, &outside] {
            fs::create_dir(folder).unwrap();
        }
        fs::write(outside.join("witness"), b"outside").unwrap();
        junction(&folder.join("link"), &outside);
        for name in ["new.zip", "new.tar", "new.7z"] {
            let archive = temp.path().join(name);
            let op = operation(FileOpType::Compress);
            let sources = vec![folder.clone()];
            FileOperationManager::perform_compress(&op, sources, Some(archive.clone())).unwrap();
            let found = members(&archive);
            let names: Vec<_> = found.keys().collect();
            assert_eq!(names, ["folder", "folder/link"], "{name}");
            let target = outside.to_str().unwrap().replace('\\', "/");
            assert_eq!(found["folder/link"].kind, 'l');
            assert_eq!(found["folder/link"].data, target);
            let output = temp.path().join(format!("out-{name}"));
            let causes = left(extract(&archive, &output));
            assert_eq!(causes, BTreeMap::from([(MemberLeft::Outside, 1)]));
            assert_eq!(contents(&output).len(), 1);
        }
        assert_eq!(fs::read(outside.join("witness")).unwrap(), b"outside");
    });
}
