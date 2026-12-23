use super::*;

#[test]
fn logos_within_the_limits_open_and_larger_ones_are_refused() {
    let folder = tempfile::tempdir().unwrap();
    let save = |name: &str, width, height| {
        let path = folder.path().join(name);
        image::RgbImage::new(width, height).save(&path).unwrap();
        path
    };
    // The largest tile Windows asks for: 310 pixels at 400 %.
    for name in ["tile.png", "tile.jpg"] {
        let logo = open_logo(&save(name, 1240, 1240)).unwrap();
        assert_eq!((logo.width(), logo.height()), (1240, 1240));
    }
    assert!(open_logo(&save("wide.png", MAX_LOGO_SIDE + 1, 1)).is_none());
    assert!(open_logo(&save("tall.png", 1, MAX_LOGO_SIDE + 1)).is_none());

    let padded = save("padded.png", 16, 16);
    assert!(open_logo(&padded).is_some());
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&padded)
        .unwrap();
    file.set_len(MAX_LOGO_BYTES).unwrap();
    assert!(open_logo(&padded).is_some());
    file.set_len(MAX_LOGO_BYTES + 1).unwrap();
    assert!(open_logo(&padded).is_none());
    assert!(open_logo(&folder.path().join("missing.png")).is_none());
}
