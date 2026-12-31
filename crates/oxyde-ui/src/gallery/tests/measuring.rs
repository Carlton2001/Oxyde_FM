use super::*;

fn left(count: usize, shown: usize) -> Left {
    let files = (0..count)
        .map(|place| {
            let path = format!("/measuring/{place}.jpg");
            let file = FileEntry {
                path: path.clone(),
                ..Default::default()
            };
            (place, Key::of(&file), path)
        })
        .collect();
    Left {
        files: RefCell::new(files),
        shown: Cell::new(shown),
        ..Default::default()
    }
}

fn places(batch: Vec<(Key, String)>) -> Vec<String> {
    batch
        .into_iter()
        .map(|(_, path)| {
            let name = path.rsplit('/').next().unwrap();
            name.trim_end_matches(".jpg").to_owned()
        })
        .collect()
}

#[test]
fn files_are_read_from_the_cards_in_view_on_then_before_them() {
    let left = left(10, 5);
    assert_eq!(places(left.take(3)), ["5", "6", "7"]);
    assert_eq!(places(left.take(3)), ["8", "9"]);
    assert_eq!(places(left.take(3)), ["2", "3", "4"]);
    left.shown.set(0);
    assert_eq!(places(left.take(3)), ["0", "1"]);
    assert!(!left.has_next());
}

#[test]
fn a_slow_folder_is_only_read_around_what_shows() {
    let left = left(2 * AHEAD, 60);
    left.slow.set(true);
    let mut read = Vec::new();
    while left.has_next() {
        read.extend(places(left.take(64)));
    }
    assert_eq!(read.len(), AHEAD + BEHIND);
    assert!(!read.contains(&"9".to_owned()) && read.contains(&"10".to_owned()));
    left.shown.set(300);
    assert!(left.has_next());
}

#[test]
fn a_header_gives_the_shape_and_its_absence_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let photo = folder.path().join("été.png");
    image::RgbImage::new(300, 200).save(&photo).unwrap();
    assert_eq!(read(photo.to_str().unwrap()), Some(Shape::Picture(1.5)));
    let text = folder.path().join("a.jpg");
    std::fs::write(&text, "not a picture").unwrap();
    assert_eq!(read(text.to_str().unwrap()), None);
    assert_eq!(read(folder.path().join("gone.jpg").to_str().unwrap()), None);
    assert_eq!(read(folder.path().to_str().unwrap()), None);
}
