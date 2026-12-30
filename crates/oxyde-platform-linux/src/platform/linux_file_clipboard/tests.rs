use super::*;

#[test]
fn copies_paste_again_cuts_paste_once_and_text_copied_elsewhere_replaces_them() {
    hold(vec!["/home/user/a".into()], false);
    for _ in 0..2 {
        assert_eq!(
            current(Some("/home/user/a")),
            Some((vec!["/home/user/a".into()], false))
        );
    }
    hold(vec!["/home/user/b".into(), "/home/user/c".into()], true);
    assert!(LinuxFileClipboard.has_file_format());
    let both = Some("/home/user/b\n/home/user/c");
    assert_eq!(
        current(both),
        Some((vec!["/home/user/b".into(), "/home/user/c".into()], true))
    );
    assert!(!LinuxFileClipboard.has_file_format());
    hold(vec!["/home/user/d".into()], false);
    assert_eq!(current(Some("copied elsewhere")), None);
    assert!(!LinuxFileClipboard.has_file_format());
}

#[test]
fn files_other_managers_offer_are_read_in_the_gnome_format() {
    let paths = vec![
        "/home/user/Été 2026/a#1.txt".to_string(),
        "/tmp/b".to_string(),
    ];
    let text = "cut\nfile:///home/user/%C3%89t%C3%A9%202026/a%231.txt\nfile:///tmp/b";
    assert_eq!(wayland::decode(text), Some((paths, true)));
    assert_eq!(
        wayland::decode("copy\r\nfile:///tmp/b\r\n"),
        Some((vec!["/tmp/b".into()], false))
    );
    for text in [
        "",
        "copy",
        "move\nfile:///tmp/b",
        "copy\nhttps://example.com/b",
    ] {
        assert_eq!(wayland::decode(text), None, "{text:?}");
    }
}

#[test]
fn uri_lists_keep_local_files_and_skip_comments_and_remote_links() {
    let text = "# copied\r\nfile:///tmp/%C3%A9%20a\r\nhttps://example.com/b\r\nfile:///tmp/c\r\n";
    assert_eq!(
        wayland::uris(text.lines()),
        Some(vec!["/tmp/é a".to_string(), "/tmp/c".to_string()])
    );
    assert_eq!(wayland::uris("https://example.com/b".lines()), None);
    // A name that is not UTF-8 goes with the others; no path holds NUL.
    let text = "file:///tmp/a%E9\nfile:///tmp/b%00C9\nfile:///tmp/c";
    assert_eq!(
        wayland::uris(text.lines()),
        Some(vec!["/tmp/a\0E9".to_string(), "/tmp/c".to_string()])
    );
    assert_eq!(
        wayland::TYPES[0],
        wayland::FORMAT,
        "the format carrying cut comes first"
    );
    assert!(wayland::TYPES.contains(&wayland::URI_LIST));
}

#[test]
fn trashed_items_are_offered_as_text_alone() {
    let trash = dirs::data_dir()
        .unwrap()
        .join("Trash/files/doc.txt")
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(dirs::data_dir().unwrap().join("Trash/info")).unwrap();
    assert!(!LinuxFileClipboard.interface_offers_files(&[trash]));
    assert_eq!(
        LinuxFileClipboard.interface_offers_files(&["/tmp/a".into()]),
        wayland::session()
    );
}

#[test]
fn outside_wayland_wl_paste_is_not_asked() {
    if wayland::session() {
        return;
    }
    assert_eq!(wayland::files(), None);
}

#[test]
fn files_offered_beside_other_data_are_read_in_the_preferred_format() {
    let types = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>()
    };
    let read = |mime_type: &str| match mime_type {
        "x-special/gnome-copied-files" => Some(b"cut\nfile:///tmp/gnome".to_vec()),
        "text/uri-list" => Some(b"file:///tmp/list\r\n".to_vec()),
        _ => None,
    };
    let both = types(&["image/png", "text/uri-list", "x-special/gnome-copied-files"]);
    assert_eq!(
        LinuxFileClipboard.files_offered(&both, &read),
        Some((vec!["/tmp/gnome".into()], true))
    );
    assert_eq!(
        LinuxFileClipboard.files_offered(&types(&["image/png", "text/uri-list"]), &read),
        Some((vec!["/tmp/list".into()], false))
    );
    assert_eq!(
        LinuxFileClipboard.files_offered(&types(&["image/png", "text/html"]), &read),
        None
    );
}
