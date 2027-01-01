use super::*;

fn key_of(source: &Path, kind: &str, detail: Detail, root: &Path) -> Option<Key> {
    Key::in_root(source, &read_stamp(source)?, kind, detail, root)
}

fn fixture() -> (tempfile::TempDir, PathBuf, Key) {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source.png");
    std::fs::write(&source, b"source signature").unwrap();
    let key = key_of(
        &source,
        "grid-image",
        Detail::Grid,
        &root.path().join("cache"),
    )
    .unwrap();
    (root, source, key)
}
fn pixels(animated: bool) -> Pixels {
    Pixels {
        bgra: RgbaImage::from_pixel(2, 3, image::Rgba([10, 20, 200, 77])),
        animated,
        limited: false,
    }
}

#[test]
fn independent_readers_reuse_png_preserving_alpha_and_bgra() {
    let (_root, source, key) = fixture();
    key.write(&pixels(false));
    let reopened = key_of(
        &source,
        "grid-image",
        Detail::Grid,
        key.file.parent().unwrap(),
    )
    .unwrap();
    let cached = reopened.read().unwrap();
    assert_eq!(cached.bgra, pixels(false).bgra);
    assert!(!cached.animated);
    let png = image::open(key.png_file()).unwrap().to_rgba8();
    assert_eq!(png.get_pixel(0, 0).0, [200, 20, 10, 77]);
}

#[test]
fn animation_metadata_survives_for_static_grid_without_replacing_animation() {
    let (_root, _, key) = fixture();
    key.write(&pixels(true));
    assert!(key.read().unwrap().animated);
    assert!(!key.read().unwrap().limited);
}

#[test]
fn changed_source_invalidates_existing_key_and_has_a_different_cache_name() {
    let (_root, source, key) = fixture();
    key.write(&pixels(false));
    std::fs::write(&source, b"new different length").unwrap();
    assert!(!key.valid());
    let next = key_of(
        &source,
        "grid-image",
        Detail::Grid,
        key.file.parent().unwrap(),
    )
    .unwrap();
    assert_ne!(key.file, next.file);
    assert!(next.read().is_none());
}

#[test]
fn pixels_of_a_source_changed_while_they_were_made_are_not_kept() {
    let (_root, source, key) = fixture();
    let (file, png) = (key.file.clone(), key.png_file());
    std::fs::write(&source, b"new different length").unwrap();
    key.persist(writer::generation(), pixels(false));
    assert!(writer::pending(&file).is_none());
    assert!(!file.exists() && !png.exists());
}

#[test]
fn only_the_listed_revision_already_on_disk_skips_decoding() {
    let (_root, source, key) = fixture();
    let listed = read_stamp(&source).unwrap();
    let again = |stamp: &Stamp| {
        Key::in_root(
            &source,
            stamp,
            "grid-image",
            Detail::Grid,
            key.file.parent().unwrap(),
        )
    };
    assert!(cached_image(&source, Some(&listed), Detail::Grid, again).is_err());
    key.write(&pixels(false));
    let image = cached_image(&source, Some(&listed), Detail::Grid, again).unwrap();
    assert_eq!(image.as_bytes(0).unwrap(), pixels(false).bgra.as_raw());
    std::fs::write(&source, b"new different length").unwrap();
    assert!(cached_image(&source, Some(&listed), Detail::Grid, again).is_err());
    assert!(cached_image(&source, None, Detail::Grid, again).is_err());
}

#[test]
fn malformed_and_oversized_cache_files_are_misses() {
    let (_root, _, key) = fixture();
    std::fs::create_dir_all(key.file.parent().unwrap()).unwrap();
    std::fs::write(&key.file, b"not a PNG").unwrap();
    assert!(key.read().is_none());
    std::fs::write(&key.file, vec![0; MAX_BYTES + 1]).unwrap();
    assert!(key.read().is_none());
}

#[test]
fn persistence_failure_and_oversized_pixels_leave_no_cache_entry() {
    let (root, _, mut key) = fixture();
    let blocked = root.path().join("blocked");
    std::fs::write(&blocked, b"not a directory").unwrap();
    key.file = blocked.join("entry_large.png");
    key.write(&pixels(false));
    assert!(key.read().is_none());
    let oversized = Pixels {
        bgra: RgbaImage::new(SIDE + 1, 1),
        animated: false,
        limited: false,
    };
    key.write(&oversized);
    assert!(key.read().is_none());
}

#[test]
fn image_and_pdf_renditions_do_not_alias_and_names_use_existing_quota() {
    let (_root, source, key) = fixture();
    let pdf = key_of(
        &source,
        "grid-pdf",
        Detail::Grid,
        key.file.parent().unwrap(),
    )
    .unwrap();
    assert_ne!(key.file, pdf.file);
    let name = key.file.file_name().unwrap().to_str().unwrap();
    assert_eq!(name.len(), 64 + ".jpg".len());
    assert!(name[..64].bytes().all(|byte| byte.is_ascii_hexdigit()));
}

#[test]
fn matching_renditions_share_a_generation_lock() {
    let (_root, source, key) = fixture();
    let other = key_of(
        &source,
        "grid-image",
        Detail::Grid,
        key.file.parent().unwrap(),
    )
    .unwrap();
    let first = generation_lock(Some(&key)).unwrap();
    let second = generation_lock(Some(&other)).unwrap();
    assert!(Arc::ptr_eq(&first, &second));
    let guard = first.lock().unwrap();
    assert!(second.try_lock().is_err());
    drop(guard);
    assert!(second.try_lock().is_ok());
}

#[test]
fn grid_rendition_is_small_jpeg() {
    let (_root, _, grid) = fixture();
    assert_eq!(grid.side, 128);
    let mut state = 42u32;
    let bgra = RgbaImage::from_fn(1024, 576, |_, _| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        image::Rgba([state as u8, (state >> 8) as u8, (state >> 16) as u8, 255])
    });
    grid.write(&Pixels {
        bgra,
        animated: false,
        limited: false,
    });
    let bytes = std::fs::read(&grid.file).unwrap();
    assert_eq!(&bytes[..2], &[0xff, 0xd8]);
    assert!(bytes.len() < 8 * 1024, "{} bytes", bytes.len());
    assert_eq!(grid.read().unwrap().bgra.dimensions(), (128, 72));
}

#[test]
fn transparent_thumbnail_over_byte_budget_is_not_persisted() {
    let (_root, source, large) = fixture();
    let grid = key_of(
        &source,
        "grid-image",
        Detail::Grid,
        large.file.parent().unwrap(),
    )
    .unwrap();
    let mut state = 42u32;
    let bgra = RgbaImage::from_fn(128, 128, |_, _| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        image::Rgba(state.to_le_bytes())
    });
    grid.write(&Pixels {
        bgra,
        animated: false,
        limited: false,
    });
    assert!(!grid.file.exists());
    assert!(!grid.png_file().exists());
}

#[test]
fn the_thumbnail_of_a_phone_is_kept_until_its_listing_tells_another_file() {
    let root = tempfile::tempdir().unwrap();
    let key = |size, modified| {
        Key::for_device(
            "mtp://Pixel 7/DCIM/a.jpg",
            size,
            modified,
            Detail::Grid,
            root.path(),
        )
    };
    key(10, 1).write(&pixels(false));
    assert_eq!(key(10, 1).read().unwrap().bgra, pixels(false).bgra);
    assert!(key(11, 1).read().is_none());
    assert!(key(10, 2).read().is_none());
}

#[test]
fn each_size_of_a_thumbnail_has_its_own_file() {
    let (_root, source, grid) = fixture();
    let cache = grid.file.parent().unwrap();
    let photo = Pixels {
        bgra: RgbaImage::from_pixel(1024, 768, image::Rgba([10, 20, 30, 255])),
        animated: false,
        limited: false,
    };
    for (detail, size) in [
        (Detail::Grid, (128, 96)),
        (Detail::Column, (256, 192)),
        (Detail::WideColumn, (512, 384)),
    ] {
        let key = key_of(&source, "grid-image", detail, cache).unwrap();
        assert!(key.read().is_none(), "{detail:?}");
        key.write(&photo);
        assert_eq!(key.read().unwrap().bgra.dimensions(), size);
    }
    // As many pixels as the column has on the screen, or the most there are.
    assert_eq!(Detail::for_column(200.0), Detail::Column);
    assert_eq!(Detail::for_column(256.0), Detail::Column);
    assert_eq!(Detail::for_column(300.0), Detail::WideColumn);
    assert_eq!(Detail::for_column(900.0), Detail::WideColumn);
}
