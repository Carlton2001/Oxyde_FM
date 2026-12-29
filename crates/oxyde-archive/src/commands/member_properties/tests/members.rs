use super::{member_properties, PropertiesReader};
use std::io::Write;

#[test]
fn an_archive_tells_what_it_holds_and_where_its_links_lead() {
    let fixture = tempfile::tempdir().unwrap();
    let archive = fixture.path().join("a.tar");
    let mut tar = tar::Builder::new(std::fs::File::create(&archive).unwrap());
    let mut add = |name: &str, kind: tar::EntryType, target: &str, data: &[u8]| {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(data.len() as u64);
        header.set_mtime(1_700_000_000);
        if !target.is_empty() {
            header.set_link_name(target).unwrap();
        }
        tar.append_data(&mut header, name, data).unwrap();
    };
    // Its folders only appear in this name.
    add("docs/deep/a.txt", tar::EntryType::Regular, "", b"12345");
    add("docs/b.txt", tar::EntryType::Regular, "", b"123");
    add("docs/same.txt", tar::EntryType::Link, "docs/b.txt", b"");
    add("to-docs", tar::EntryType::Symlink, "docs", b"");
    add("lost", tar::EntryType::Symlink, "../out", b"");
    tar.into_inner().unwrap().flush().unwrap();

    let of = |internal: &str| member_properties(&archive, internal, internal).unwrap();
    let docs = of("docs");
    assert!(docs.is_dir && docs.is_calculated && docs.link_target.is_none());
    assert_eq!(
        (docs.size, docs.files_count, docs.folders_count),
        (11, Some(3), Some(1))
    );
    let link = of("to-docs");
    assert_eq!(link.link_target.as_deref(), Some("docs"));
    assert!(link.is_dir && !link.is_calculated && link.files_count.is_none());
    let lost = of("lost");
    assert!(lost.is_broken_link);
    assert_eq!(lost.link_target.as_deref(), Some("../out"));
    let same = of("docs/same.txt");
    assert_eq!((same.size, same.link_target), (3, None));
    assert_eq!(same.modified, 1_700_000_000_000);
    assert!(member_properties(&archive, "missing", "missing").is_err());

    // Several items of an archive: its index is read once, and gives the same.
    let mut reader = PropertiesReader::new(&|| Ok(()));
    let path = |internal: &str| archive.join(internal).to_string_lossy().into_owned();
    let first = reader.read(&path("docs")).unwrap();
    assert_eq!(
        (first.size, first.files_count),
        (docs.size, docs.files_count)
    );
    let mut changed = std::fs::OpenOptions::new()
        .write(true)
        .open(&archive)
        .unwrap();
    changed.write_all(&[0xff; 512]).unwrap();
    assert!(member_properties(&archive, "lost", "lost").is_err());
    let second = reader.read(&path("lost")).unwrap();
    assert_eq!(second.link_target.as_deref(), Some("../out"));
    assert!(reader.read(&path("missing")).is_err());
    let mut stopped = PropertiesReader::new(&|| Err(std::io::ErrorKind::Interrupted.into()));
    assert!(stopped.read(&path("docs")).is_err());
}

/// Each compared with each, these would take minutes.
#[test]
fn a_large_selection_is_read_at_once() {
    let fixture = tempfile::tempdir().unwrap();
    let archive = fixture.path().join("a.tar");
    let mut tar = tar::Builder::new(std::fs::File::create(&archive).unwrap());
    let names: Vec<String> = (0..20_000)
        .map(|index| format!("folder/f{index}"))
        .collect();
    for name in &names {
        let mut header = tar::Header::new_gnu();
        header.set_size(1);
        tar.append_data(&mut header, name, &b"x"[..]).unwrap();
    }
    tar.into_inner().unwrap().flush().unwrap();
    let started = std::time::Instant::now();
    let mut reader = PropertiesReader::new(&|| Ok(()));
    for name in &names {
        let path = archive.join(name).to_string_lossy().into_owned();
        assert_eq!(reader.read(&path).unwrap().size, 1);
    }
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}
