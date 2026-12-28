use super::*;

#[cfg(target_os = "windows")]
#[test]
fn names_a_phone_takes_become_names_windows_takes() {
    for (name, expected) in [
        ("IMG_2024.jpg", "IMG_2024.jpg"),
        ("été 日本.txt", "été 日本.txt"),
        ("12:30 a/b\\c?.txt", "12_30 a_b_c_.txt"),
        ("fin. .", "fin___"),
        ("CON", "_CON"),
        ("com1.txt", "_com1.txt"),
        ("COM0", "COM0"),
        ("console", "console"),
        ("..", "__"),
        (".nomedia", ".nomedia"),
    ] {
        assert_eq!(local(name), expected, "{name}");
    }
}

#[test]
fn a_temporary_name_stays_hidden_and_near_the_name_it_stands_for() {
    let first = beside("photo.jpg");
    assert!(first.starts_with(".photo.jpg.oxyde-"), "{first}");
    assert_ne!(first, beside("photo.jpg"));
    assert!(beside(&"é".repeat(255)).encode_utf16().count() <= 255);
}
