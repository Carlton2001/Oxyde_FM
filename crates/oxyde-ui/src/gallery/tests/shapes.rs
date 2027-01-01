use super::*;

fn file(name: &str) -> FileEntry {
    FileEntry {
        path: format!("/photos/{name}"),
        name: name.into(),
        size: name.len() as u64 * 1000,
        ..Default::default()
    }
}

#[test]
fn photos_videos_and_covers_fill_their_card_and_nothing_else_does() {
    assert_eq!(shape(&file("a.JPG")), Shape::Picture(4.0 / 3.0));
    assert_eq!(shape(&file("a.mp4")), Shape::Picture(16.0 / 9.0));
    assert_eq!(shape(&file("a.Mp3")), Shape::Picture(1.0));
    // No tag a worker reads: they never have a cover.
    for name in ["a.svg", "a.ico", "a.pdf", "a.mid", "a.wma", "a.txt", "a"] {
        assert_eq!(shape(&file(name)), Shape::Card, "{name}");
    }
    let folder = FileEntry {
        is_dir: true,
        ..file("a.jpg")
    };
    assert_eq!(shape(&folder), Shape::Card);
    // Reading it would download it.
    let online = FileEntry {
        is_cloud_placeholder: true,
        ..file("a.jpg")
    };
    assert_eq!(shape(&online), Shape::Card);
}

#[test]
fn proportions_stay_within_what_a_column_can_show() {
    assert_eq!(Shape::of(3000, 2000), Shape::Picture(1.5));
    assert_eq!(Shape::of(8000, 1000), Shape::Picture(WIDEST));
    assert_eq!(Shape::of(1000, 9000), Shape::Picture(NARROWEST));
    assert_eq!(Shape::of(64, 64), Shape::Card);
    assert_eq!(Shape::of(500, 0), Shape::Card);
}

#[test]
fn a_thumbnail_corrects_what_was_read_before_it() {
    let photo = file("b.jpg");
    let key = Key::of(&photo);
    assert!(!is_known(key));
    learn([(key, Shape::of(3000, 2000))]);
    assert!(is_known(key));
    assert_eq!(shape(&photo), Shape::Picture(1.5));
    let before = revision();
    // Rounded to whole pixels, it says the same.
    assert!(!correct(key, Some((512, 341)), shape(&photo)));
    assert_eq!(revision(), before);
    assert!(correct(key, Some((341, 512)), shape(&photo)));
    assert_ne!(revision(), before);
    // Read late, the header does not come back over it.
    learn([(key, Shape::of(3000, 2000))]);
    assert_eq!(shape(&photo), Shape::Picture(341.0 / 512.0));
    // Renamed, it keeps the shape it had, which stays to be read.
    let renamed = file("c.jpg");
    assert_eq!(shape(&renamed), shape(&photo));
    assert!(!is_known(Key::of(&renamed)));
    // Without a thumbnail, its icon and its name show.
    assert!(correct(key, None, shape(&photo)));
    assert_eq!(shape(&photo), Shape::Card);
    // Written again, it is another picture.
    let changed = FileEntry { size: 11, ..photo };
    assert_eq!(shape(&changed), Shape::Picture(4.0 / 3.0));
}

#[test]
fn a_failed_thumbnail_is_forgotten_but_what_was_read_is_not() {
    let (broken, icon) = (file("failed.jpg"), file("tiny-one.jpg"));
    let guess = shape(&broken);
    correct(Key::of(&broken), None, guess);
    correct(Key::of(&icon), Some((16, 16)), shape(&icon));
    assert_eq!(shape(&broken), Shape::Card);
    let before = revision();
    forget_failures();
    assert_eq!(shape(&broken), guess);
    assert!(!is_known(Key::of(&broken)));
    assert_eq!(shape(&icon), Shape::Card);
    assert_ne!(revision(), before);
}
