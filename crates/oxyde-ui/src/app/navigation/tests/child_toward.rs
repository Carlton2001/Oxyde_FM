use super::child_toward;

#[test]
fn the_folder_just_left_keeps_the_slashes_of_its_uri() {
    let left = "mtp://Pixel 7/Stockage interne/DCIM/Camera";
    for (ancestor, child) in [
        ("mtp://Pixel 7", "mtp://Pixel 7/Stockage interne"),
        (
            "mtp://Pixel 7/Stockage interne",
            "mtp://Pixel 7/Stockage interne/DCIM",
        ),
    ] {
        assert_eq!(child_toward(ancestor, left).as_deref(), Some(child));
    }
    assert_eq!(child_toward("mtp://Pixel 8", left), None);
    let separator = std::path::MAIN_SEPARATOR;
    assert_eq!(
        child_toward("folder", &format!("folder{separator}a{separator}b")),
        Some(format!("folder{separator}a"))
    );
}
