//! What an archive says of its members that Oxyde does not use: a change of the others leaves it.
use super::*;

/// By member: what an independent reader finds of it.
type Told = BTreeMap<String, Vec<String>>;

const FOLDER: &str = "folder";
const CHANGED: &str = "changed.txt";
const REMOVED: &str = "removed.txt";

fn long(name: &str) -> String {
    format!("{FOLDER}/{}/{name}", "l".repeat(120))
}

fn write_tar(output: impl Write) {
    let mut writer = tar::Builder::new(output);
    let mut add = |name: &str, link: Option<&str>, records: &[(&str, &[u8])]| {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o640);
        header.set_uid(1234);
        // Too large for the octal digits of the header.
        header.set_gid(4_000_000_000);
        header.set_username("camille").unwrap();
        header.set_groupname("les amis").unwrap();
        header.set_mtime(1_600_000_000);
        if !records.is_empty() {
            writer
                .append_pax_extensions(records.iter().copied())
                .unwrap();
        }
        match link {
            Some(target) => {
                header.set_entry_type(EntryType::Symlink);
                header.set_size(0);
                writer.append_link(&mut header, name, target).unwrap();
            }
            None if name == FOLDER || name.ends_with("/") => {
                header.set_entry_type(EntryType::Directory);
                header.set_size(0);
                writer.append_data(&mut header, name, &b""[..]).unwrap();
            }
            None => {
                header.set_size(name.len() as u64);
                writer
                    .append_data(&mut header, name, name.as_bytes())
                    .unwrap();
            }
        }
    };
    let date: (&str, &[u8]) = ("mtime", b"1600000000.123456789");
    let attribute: (&str, &[u8]) = ("SCHILY.xattr.user.note", b"\xff\0=7 a=b");
    add(FOLDER, None, &[date]);
    add("folder/plain.txt", None, &[]);
    add("folder/dated.txt", None, &[date, attribute]);
    add("folder/link", Some("dated.txt"), &[date]);
    let name = long("");
    add("folder/deep/", None, &[("path", name.as_bytes()), date]);
    // Their names, and the target of this one, do not fit in a header.
    let name = long("dated.txt");
    add(
        "folder/named",
        None,
        &[("path", name.as_bytes()), date, attribute],
    );
    let (name, target) = (long("link"), "t".repeat(150));
    let target = ("linkpath", target.as_bytes());
    add(
        "folder/leads",
        Some("x"),
        &[date, ("path", name.as_bytes()), target],
    );
    add(CHANGED, None, &[date, attribute]);
    add(REMOVED, None, &[]);
    writer.into_inner().unwrap().flush().unwrap();
}

fn tar_told(input: impl std::io::Read) -> Told {
    let mut told = Told::new();
    for entry in tar::Archive::new(input).entries().unwrap() {
        let mut entry = entry.unwrap();
        let mut said = Vec::new();
        for record in entry.pax_extensions().unwrap().into_iter().flatten() {
            let record = record.unwrap();
            if !matches!(record.key().unwrap(), "path" | "linkpath") {
                said.push(format!(
                    "{}={:?}",
                    record.key().unwrap(),
                    record.value_bytes()
                ));
            }
        }
        let header = entry.header();
        let (user, group) = (header.uid().ok(), header.gid().ok());
        let names = (header.username().unwrap(), header.groupname().unwrap());
        said.push(format!("{user:?} {group:?} {names:?}"));
        said.push(format!("{:?}", entry.link_name_bytes()));
        let path = String::from_utf8(entry.path_bytes().into_owned()).unwrap();
        told.insert(path.trim_end_matches('/').to_owned(), said);
    }
    told
}

/// Its comment is in UTF-8, which its flags do not tell, as many programs leave it.
const UNTOLD: &str = "folder/script";

/// (name, attributes, comment)
const WINDOWS: [(&str, u32, &str); 5] = [
    (FOLDER, 0x12, "Le dossier"),
    ("folder/hidden.txt", 0x23, "Lisez « ceci »\r\ndeux lignes"),
    (UNTOLD, 0o100755 << 16 | 0x21, "Écrit"),
    (CHANGED, 0x26, "as it was"),
    (REMOVED, 0x20, ""),
];
const COMMENT: &[u8] = b"Not a text: \xff\xfe\0 and PK\x01\x02";

fn write_zip(path: &Path) {
    let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
    writer.set_raw_comment(COMMENT.into()).unwrap();
    for (name, attributes, comment) in WINDOWS {
        let unix = attributes >> 16 != 0;
        let options = zip::write::SimpleFileOptions::default()
            .external_attributes(attributes)
            .system(if unix {
                zip::System::Unix
            } else {
                zip::System::Dos
            })
            .into_full_options()
            .with_file_comment(comment);
        if name == FOLDER {
            writer.add_directory("folder/", options).unwrap();
        } else {
            writer.start_file(name, options).unwrap();
            writer.write_all(name.as_bytes()).unwrap();
        }
    }
    writer.finish().unwrap();
    let mut bytes = fs::read(path).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let start = zip.by_name(UNTOLD).unwrap().central_header_start() as usize;
    assert_eq!(bytes[start + 9], 8);
    bytes[start + 9] = 0;
    fs::write(path, bytes).unwrap();
}

fn zip_told(path: &Path) -> Told {
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    assert_eq!(zip.comment(), COMMENT, "{}", path.display());
    let mut told = Told::new();
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).unwrap();
        let said = vec![
            format!("{:?} {:#x}", entry.system(), entry.external_attributes()),
            String::from_utf8_lossy(entry.comment_raw()).into_owned(),
        ];
        let name = entry.name().unwrap().trim_end_matches('/').to_owned();
        told.insert(name, said);
    }
    told
}

fn write_seven(path: &Path) {
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter};
    let mut writer = ArchiveWriter::create(path).unwrap();
    for (name, attributes, _) in WINDOWS {
        let folder = name == FOLDER;
        let mut entry = match folder {
            true => ArchiveEntry::new_directory(name),
            false => ArchiveEntry::new_file(name),
        };
        entry.has_windows_attributes = true;
        let unix = if attributes >> 16 == 0 { 0 } else { 0x8000 };
        entry.windows_attributes = attributes | unix;
        let content = (!folder).then_some(name.as_bytes());
        writer.push_archive_entry(entry, content).unwrap();
    }
    writer.finish().unwrap();
}

fn seven_told(path: &Path) -> Told {
    let password = sevenz_rust2::Password::empty();
    let archive = sevenz_rust2::ArchiveReader::open(path, password).unwrap();
    let files = archive.archive().files.iter();
    let told = |file: &sevenz_rust2::ArchiveEntry| {
        let attributes = format!("{:#x}", file.windows_attributes);
        (file.name.clone(), vec![attributes])
    };
    files.map(told).collect()
}

fn told(path: &Path) -> Told {
    let file = || fs::File::open(path).unwrap();
    match path.extension().unwrap().to_str().unwrap() {
        "zip" => zip_told(path),
        "7z" => seven_told(path),
        "gz" => tar_told(flate2::read::MultiGzDecoder::new(file())),
        _ => tar_told(file()),
    }
}

pub fn a_change_keeps_what_the_archive_says_of_the_others() {
    native(check);
}

fn check() {
    let root = tempfile::tempdir().unwrap();
    let path = |name: &str| root.path().join(name);
    write_zip(&path("told.zip"));
    write_seven(&path("told.7z"));
    write_tar(fs::File::create(path("told.tar")).unwrap());
    let output = fs::File::create(path("told.tar.gz")).unwrap();
    write_tar(flate2::write::GzEncoder::new(output, Default::default()));
    for name in ["told.zip", "told.7z", "told.tar", "told.tar.gz"] {
        let archive = path(name);
        let mut expected = told(&archive);
        assert!(expected.len() >= 5, "{name}: {expected:?}");

        // One leaves, one gets another name, one another content.
        delete(&archive.join(REMOVED)).unwrap();
        expected.remove(REMOVED).unwrap();
        assert_eq!(told(&archive), expected, "{name}");
        rename(&archive, FOLDER, "élan").unwrap();
        let renamed = expected.into_iter().map(|(name, said)| {
            let name = name.strip_prefix(FOLDER).map(|name| format!("élan{name}"));
            (name.unwrap_or_else(|| CHANGED.into()), said)
        });
        let mut expected: Told = renamed.collect();
        assert_eq!(told(&archive), expected, "{name}");
        let new = path(CHANGED);
        fs::write(&new, "new").unwrap();
        let op = operation(FileOpType::Copy);
        op.lock().unwrap().sources = vec![new.clone()];
        let replace = oxyde_platform_api::models::ConflictAction::Replace;
        let answer = Some([(new.to_string_lossy().into_owned(), replace)].into());
        FileOperationManager::perform_copy(&op, vec![new], Some(archive.clone()), false, answer)
            .unwrap();
        let mut found = told(&archive);
        // The file of the disk is another: nothing of the member it replaces is said of it.
        let before = expected.remove(CHANGED).unwrap();
        let after = found.remove(CHANGED).unwrap();
        assert_ne!(after, before, "{name}");
        assert!(!after.concat().contains("xattr"), "{name}: {after:?}");
        assert_eq!(found, expected, "{name}");
        // Oxyde reads its own archive.
        let out = path(&format!("out-{name}"));
        fs::create_dir(&out).unwrap();
        FileOperationManager::perform_extract(
            &operation(FileOpType::Extract),
            vec![archive.clone()],
            Some(out.clone()),
        )
        .unwrap();
    }
}
