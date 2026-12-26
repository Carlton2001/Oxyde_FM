use super::*;

fn named(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn a_heic_photo_tells_the_originals() {
    let folders = [named(&["IMG_2.MOV"]), named(&["IMG_1.JPG", "IMG_1.HEIC"])];
    assert!(gives_originals(folders));
    assert!(!gives_originals([named(&["IMG_1.JPG", "IMG_2.MOV"])]));
    assert!(!gives_originals([]));
}

#[test]
fn a_large_library_is_not_read_through() {
    let mut asked = 0;
    let folders = std::iter::from_fn(|| {
        asked += 1;
        Some(vec!["IMG_1.JPG".to_string(); 90])
    });
    assert!(!gives_originals(folders));
    assert_eq!(asked, 3);
}
