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

#[test]
fn a_photo_is_looked_for_under_the_name_of_the_other_setting() {
    let folder = "mtp://Phone/Internal/202611__";
    let names = renamed_photo(&format!("{folder}/IMG_1.JPG"));
    assert_eq!(names[0], format!("{folder}/IMG_1.HEIC"));
    assert!(names.contains(&format!("{folder}/IMG_1.heic")));
    assert_eq!(renamed_photo("IMG_1.heic")[0], "IMG_1.JPG");
    // The video of a Live Photo beside it is another file, which keeps its name.
    assert!(renamed_photo("IMG_1.MOV").is_empty());
    assert!(renamed_photo("a.folder/IMG_1").is_empty());
}
