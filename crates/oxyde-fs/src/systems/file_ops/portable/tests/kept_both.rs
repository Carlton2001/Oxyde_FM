//! « Keep both » from, to and on a phone.
use super::fake::{Phone, STORAGE};
use super::transfer_tests::{decided, tree, Outcome};
use super::*;
use crate::systems::file_ops::{FileOpType, ItemOutcome};
use crate::systems::given_names::latecomer;
use std::fs;
use ConflictAction::{KeepBoth, Replace, Skip};

fn transfer(
    kind: FileOpType,
    sources: &[&str],
    target: &str,
    decisions: &[(&str, ConflictAction)],
) -> Outcome {
    decided(kind, sources, target, decisions.iter().copied(), |_| {})
}

/// The names given to the sources of `op`, in their order.
fn names(op: &Arc<Mutex<FileOperation>>) -> Vec<String> {
    let op = op.lock().unwrap();
    let destinations = op.item_destinations();
    let name = |source| Path::new(&destinations[source]).file_name().unwrap();
    let names = op.sources.iter().map(name);
    names
        .map(|name| name.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn what_a_phone_gives_is_kept_beside_what_the_computer_has() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let phone = Phone::plug();
        let disk = tempfile::tempdir().unwrap();
        let photo = phone.file("photo.jpg", b"phone");
        let album = phone.folder("Album");
        phone.folder("Album/sous");
        let below = phone.file("Album/sous/a.txt", b"phone");
        let other = phone.folder("Autre");
        let inner = phone.file("Autre/b.txt", b"phone");
        phone.file("Autre/b (2).txt", b"phone too");
        fs::create_dir_all(disk.path().join("Album/sous")).unwrap();
        fs::create_dir(disk.path().join("Autre")).unwrap();
        for name in ["photo.jpg", "Album/sous/a.txt", "Autre/b.txt"] {
            fs::write(disk.path().join(name), "disk").unwrap();
        }
        let op = transfer(
            kind.clone(),
            &[&photo, &album, &other],
            disk.path().to_str().unwrap(),
            &[
                (&photo, KeepBoth),
                (&album, KeepBoth),
                (&below, Skip),
                (&other, Replace),
                (&inner, KeepBoth),
            ],
        )
        .done();
        assert_eq!(names(&op), ["photo (2).jpg", "Album (2)", "Autre"]);
        let expected = [
            "Album (2)/",
            "Album (2)/sous/",
            "Album (2)/sous/a.txt",
            "Album/",
            "Album/sous/",
            "Album/sous/a.txt",
            "Autre/",
            "Autre/b (2).txt",
            "Autre/b (3).txt",
            "Autre/b.txt",
            "photo (2).jpg",
            "photo.jpg",
        ];
        assert_eq!(tree(disk.path()), expected);
        let read = |name: &str| fs::read_to_string(disk.path().join(name)).unwrap();
        assert_eq!(read("photo.jpg"), "disk");
        assert_eq!(read("Album (2)/sous/a.txt"), "phone");
        assert_eq!(read("Autre/b (3).txt"), "phone");
        assert_eq!(phone.tree().is_empty(), kind == FileOpType::Move);
    }
}

#[test]
fn a_name_taken_on_the_computer_meanwhile_gives_way_to_the_next_one() {
    let phone = Phone::plug();
    let disk = tempfile::tempdir().unwrap();
    let photo = phone.file("photo.jpg", b"phone");
    let album = phone.folder("Album");
    phone.file("Album/a.txt", b"phone");
    fs::create_dir(disk.path().join("Album")).unwrap();
    fs::write(disk.path().join("photo.jpg"), "disk").unwrap();
    latecomer::comes(disk.path(), 2, false);
    let decisions = [(photo.as_str(), KeepBoth), (album.as_str(), KeepBoth)];
    let target = disk.path().to_str().unwrap();
    let op = transfer(FileOpType::Move, &[&photo, &album], target, &decisions).done();
    assert_eq!(names(&op), ["photo (3).jpg", "Album (3)"]);
    let read = |name: &str| fs::read_to_string(disk.path().join(name)).unwrap();
    assert_eq!(read("photo (2).jpg"), "latecomer");
    assert_eq!(read("photo (3).jpg"), "phone");
    assert_eq!(read("Album (3)/a.txt"), "phone");
    assert_eq!(phone.tree(), [""; 0]);
}

#[test]
fn what_the_computer_sends_is_kept_beside_what_a_phone_has() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let disk = tempfile::tempdir().unwrap();
        let path = |name: &str| disk.path().join(name).to_str().unwrap().to_owned();
        fs::create_dir_all(path("Album/sous")).unwrap();
        fs::write(path("photo.jpg"), "disk").unwrap();
        fs::write(path("Album/a.txt"), "disk").unwrap();
        fs::write(path("Album/a (2).txt"), "disk too").unwrap();
        fs::write(path("Album/sous/b.txt"), "disk").unwrap();
        let phone = Phone::plug();
        phone.file("Photo.jpg", b"phone");
        phone.folder("Album");
        phone.file("Album/a.txt", b"phone");
        phone.folder("Album/sous");
        let [photo, album] = ["photo.jpg", "Album"].map(path);
        let (file, folder) = (
            Path::new(&album).join("a.txt"),
            Path::new(&album).join("sous"),
        );
        let decisions = [
            (photo.as_str(), KeepBoth),
            (album.as_str(), Replace),
            (file.to_str().unwrap(), KeepBoth),
            (folder.to_str().unwrap(), KeepBoth),
        ];
        let sources = [photo.as_str(), album.as_str()];
        let op = transfer(kind.clone(), &sources, STORAGE, &decisions).done();
        assert_eq!(names(&op), ["photo (2).jpg", "Album"]);
        let expected = [
            "Album/",
            "Album/a (2).txt",
            "Album/a (3).txt",
            "Album/a.txt",
            "Album/sous (2)/",
            "Album/sous (2)/b.txt",
            "Album/sous/",
            "Photo.jpg",
            "photo (2).jpg",
        ];
        assert_eq!(phone.tree(), expected);
        assert_eq!(phone.content("Album/a.txt").unwrap(), b"phone");
        assert_eq!(phone.content("Album/a (3).txt").unwrap(), b"disk");
        assert_eq!(tree(disk.path()).is_empty(), kind == FileOpType::Move);
    }
}

#[test]
fn a_move_on_a_phone_that_keeps_both_renames_where_it_can() {
    // As the device moves and renames, does not move, then has the name in both folders.
    for case in 0..3 {
        let phone = Phone::plug();
        let album = phone.folder("Album");
        phone.file("Album/a.txt", b"nouveau");
        let file = phone.file("b.txt", b"nouveau");
        let target = phone.folder("Cible");
        phone.folder("Cible/Album");
        phone.file("Cible/b.txt", b"ancien");
        match case {
            0 => {}
            1 => phone.without_moves(),
            _ => {
                phone.file("b (2).txt", b"autre");
                phone.folder("Album (2)");
            }
        }
        let before = phone.tree();
        let decisions = [(album.as_str(), KeepBoth), (file.as_str(), KeepBoth)];
        let outcome = transfer(FileOpType::Move, &[&album, &file], &target, &decisions);
        assert_eq!(outcome.items(), [ItemOutcome::Completed; 2]);
        assert_eq!(names(&outcome.done()), ["Album (2)", "b (2).txt"]);
        let arrived = [
            "Cible/Album (2)/",
            "Cible/Album (2)/a.txt",
            "Cible/b (2).txt",
        ];
        let gone = |path: &String| !path.starts_with("Album/") && path != "b.txt";
        let stays = before.into_iter().filter(gone);
        let mut expected: Vec<_> = stays.chain(arrived.map(String::from)).collect();
        expected.sort();
        assert_eq!(phone.tree(), expected, "{case}");
        assert_eq!(phone.requests().contains(&"write"), case > 0);
        assert_eq!(phone.content("Cible/b (2).txt").unwrap(), b"nouveau");
        assert_eq!(phone.content("Cible/b.txt").unwrap(), b"ancien");
    }
}

#[test]
fn a_copy_on_a_phone_keeps_both_below_the_folders_it_merges() {
    let phone = Phone::plug();
    let album = phone.folder("Album");
    let file = phone.file("Album/a.txt", b"nouveau");
    phone.file("Album/a (2).txt", b"autre");
    let target = phone.folder("Cible");
    phone.folder("Cible/Album");
    phone.file("Cible/Album/a.txt", b"ancien");
    let decisions = [(album.as_str(), Replace), (file.as_str(), KeepBoth)];
    transfer(FileOpType::Copy, &[&album], &target, &decisions).done();
    assert_eq!(phone.content("Cible/Album/a.txt").unwrap(), b"ancien");
    assert_eq!(phone.content("Cible/Album/a (2).txt").unwrap(), b"autre");
    assert_eq!(phone.content("Cible/Album/a (3).txt").unwrap(), b"nouveau");
}

#[test]
fn a_file_and_a_folder_of_one_name_are_both_kept_on_a_phone() {
    let phone = Phone::plug();
    phone.folder("x");
    let disk = tempfile::tempdir().unwrap();
    let source = disk.path().join("x");
    fs::write(&source, "fichier").unwrap();
    let source = source.to_str().unwrap();
    transfer(FileOpType::Copy, &[source], STORAGE, &[(source, KeepBoth)]).done();
    assert_eq!(phone.tree(), ["x (2)", "x/"]);
}

/// Some devices accept the request and move nothing.
#[test]
fn an_item_a_phone_did_not_move_keeps_the_name_it_had() {
    let phone = Phone::plug();
    let file = phone.file("b.txt", b"nouveau");
    let target = phone.folder("Cible");
    phone.file("Cible/b.txt", b"ancien");
    phone.pretending_to_move();
    let before = phone.tree();
    let outcome = transfer(FileOpType::Move, &[&file], &target, &[(&file, KeepBoth)]);
    outcome.result.unwrap_err();
    assert_eq!(phone.tree(), before);
    assert_eq!(phone.content("b.txt").unwrap(), b"nouveau");
}

/// A device does not tell the case of its names apart.
#[test]
fn folders_that_differ_by_case_share_the_free_names_of_the_one_they_reach() {
    let phone = Phone::plug();
    phone.folder("Cible");
    phone.folder("Cible/D");
    phone.file("Cible/D/a.txt", b"ancien");
    let disk = tempfile::tempdir().unwrap();
    let folders = ["1/D", "2/d"].map(|name| disk.path().join(name));
    for (folder, content) in folders.iter().zip(["un", "deux"]) {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("a.txt"), content).unwrap();
    }
    let text = |path: &Path| path.to_str().unwrap().to_owned();
    let files = folders.each_ref().map(|folder| text(&folder.join("a.txt")));
    let folders = folders.each_ref().map(|folder| text(folder));
    let decisions = [
        (folders[0].as_str(), Replace),
        (files[0].as_str(), KeepBoth),
        (folders[1].as_str(), Replace),
        (files[1].as_str(), KeepBoth),
    ];
    let sources = [folders[0].as_str(), folders[1].as_str()];
    let target = format!("{STORAGE}/Cible");
    transfer(FileOpType::Copy, &sources, &target, &decisions).done();
    assert_eq!(phone.content("Cible/D/a.txt").unwrap(), b"ancien");
    assert_eq!(phone.content("Cible/D/a (2).txt").unwrap(), b"un");
    assert_eq!(phone.content("Cible/D/a (3).txt").unwrap(), b"deux");
}

/// Sources of one name: the first has it, the others are numbered, folders merge.
#[test]
fn a_phone_gives_takes_and_moves_several_items_of_one_name() {
    let items = ["1/a.txt", "2/A.txt", "1/D/x", "2/D/x", "2/D/y", "3/D"];
    let sources = ["1/a.txt", "2/A.txt", "1/D", "2/D", "3/D"];
    let expected = ["A (2).txt", "D/", "D (2)", "D/x", "D/x (2)", "D/y", "a.txt"];
    let mut expected = expected.map(String::from);
    expected.sort();
    for kind in [FileOpType::Copy, FileOpType::Move] {
        for (from_phone, to_phone) in [(true, true), (true, false), (false, true)] {
            let (phone, disk) = (Phone::plug(), tempfile::tempdir().unwrap());
            let root = match from_phone {
                true => STORAGE.to_owned(),
                false => disk.path().to_str().unwrap().to_owned(),
            };
            let place = |name: &str| match from_phone {
                true => format!("{root}/{name}"),
                false => {
                    let path = name
                        .split('/')
                        .fold(PathBuf::from(&root), |path, it| path.join(it));
                    path.to_str().unwrap().to_owned()
                }
            };
            for folder in ["1", "2", "3", "1/D", "2/D"] {
                match from_phone {
                    true => drop(phone.folder(folder)),
                    false => fs::create_dir_all(place(folder)).unwrap(),
                }
            }
            for name in items {
                match from_phone {
                    true => drop(phone.file(name, name.as_bytes())),
                    false => fs::write(place(name), name).unwrap(),
                }
            }
            let target = match to_phone {
                true => phone.folder("Cible"),
                false => {
                    fs::create_dir(disk.path().join("Cible")).unwrap();
                    disk.path().join("Cible").to_str().unwrap().to_owned()
                }
            };
            let sources = sources.map(place);
            let sources = sources.each_ref().map(String::as_str);
            let case = format!("{kind:?} {from_phone} {to_phone}");
            let op = transfer(kind.clone(), &sources, &target, &[]).done();
            let caseless = to_phone || cfg!(windows);
            let second = if caseless { "A (2).txt" } else { "A.txt" };
            assert_eq!(names(&op), ["a.txt", second, "D", "D", "D (2)"], "{case}");
            let states = op.lock().unwrap().item_states();
            assert_eq!(states, [ItemOutcome::Completed; 5], "{case}");
            if !caseless {
                continue;
            }
            let arrived = match to_phone {
                true => {
                    let below = |path: String| Some(path.strip_prefix("Cible/")?.to_owned());
                    phone
                        .tree()
                        .into_iter()
                        .filter_map(below)
                        .filter(|path| !path.is_empty())
                        .collect()
                }
                false => tree(&disk.path().join("Cible")),
            };
            assert_eq!(arrived, expected, "{case}");
            let read = |name: &str| match to_phone {
                true => phone.content(&format!("Cible/{name}")).unwrap(),
                false => fs::read(disk.path().join("Cible").join(name)).unwrap(),
            };
            assert_eq!(read("A (2).txt"), b"2/A.txt", "{case}");
            assert_eq!(read("D/x"), b"1/D/x", "{case}");
            assert_eq!(read("D/x (2)"), b"2/D/x", "{case}");
            assert_eq!(read("D (2)"), b"3/D", "{case}");
        }
    }
}

#[test]
fn what_is_skipped_stays_whatever_a_phone_lacks() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        // To the computer, then on the phone, then from the computer.
        for way in 0..3 {
            let (phone, disk) = (Phone::plug(), tempfile::tempdir().unwrap());
            let (from, to) = (disk.path().join("from"), disk.path().join("to"));
            let on_phone = |name: &str, folder: bool, content: &[u8]| match folder {
                true => phone.folder(name),
                false => phone.file(name, content),
            };
            let on_disk = |root: &Path, name: &str, folder: bool, content: &[u8]| {
                let path = name
                    .split('/')
                    .fold(root.to_path_buf(), |path, it| path.join(it));
                match folder {
                    true => fs::create_dir_all(&path).unwrap(),
                    false => fs::write(&path, content).unwrap(),
                }
                path.to_str().unwrap().to_owned()
            };
            on_phone("from", true, b"");
            on_phone("to", true, b"");
            on_disk(&from, "d", true, b"");
            on_disk(&to, "d", true, b"");
            let mut paths = std::collections::HashMap::new();
            for (name, folder) in [
                ("d", true),
                ("d/a", false),
                ("d/seul", false),
                ("d/sub", true),
                ("d/sub/b", false),
                ("d/sub/seul", false),
            ] {
                let path = match way {
                    2 => on_disk(&from, name, folder, b"new"),
                    _ => on_phone(&format!("from/{name}"), folder, b"new"),
                };
                paths.insert(name, path);
                if !name.ends_with("seul") {
                    match way {
                        0 => on_disk(&to, name, folder, b"old"),
                        _ => on_phone(&format!("to/{name}"), folder, b"old"),
                    };
                }
            }
            let decisions = [
                (paths["d"].as_str(), Skip),
                (paths["d/a"].as_str(), KeepBoth),
                (paths["d/sub"].as_str(), Skip),
                (paths["d/sub/b"].as_str(), Skip),
            ];
            let target = match way {
                0 => to.to_str().unwrap().to_owned(),
                _ => format!("{STORAGE}/to"),
            };
            transfer(kind.clone(), &[&paths["d"]], &target, &decisions).done();
            let below = |root: &str| {
                let within = |path: String| Some(path.strip_prefix(root)?.to_owned());
                let within = phone.tree().into_iter().filter_map(within);
                within.filter(|path| !path.is_empty()).collect::<Vec<_>>()
            };
            let (left, arrived) = match way {
                0 => (below("from/"), tree(&to)),
                1 => (below("from/"), below("to/")),
                _ => (tree(&from), below("to/")),
            };
            let case = format!("{kind:?} {way}");
            assert_eq!(
                arrived,
                ["d/", "d/a", "d/a (2)", "d/sub/", "d/sub/b"],
                "{case}"
            );
            let mut stays = vec!["d/", "d/a", "d/seul", "d/sub/", "d/sub/b", "d/sub/seul"];
            if kind == FileOpType::Move {
                stays.remove(1);
            }
            assert_eq!(left, stays, "{case}");
        }
    }
}
