use super::*;

fn key_of(source: &Path, kind: &str, detail: Detail, root: &Path) -> Option<Key> {
    Key::in_root(source, &read_stamp(source)?, kind, detail, root)
}

#[test]
fn audio_thumbnails_share_one_disk_blob_and_keep_independent_source_revisions() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first.mp3");
    let second = root.path().join("second.flac");
    std::fs::write(&first, b"first source").unwrap();
    std::fs::write(&second, b"second source").unwrap();
    let cache = root.path().join("cache");
    let first_key = key_of(&first, "grid-audio-cover-v2", Detail::Grid, &cache).unwrap();
    let second_key = key_of(&second, "grid-audio-cover-v2", Detail::Grid, &cache).unwrap();
    let pixels = Pixels {
        bgra: RgbaImage::from_pixel(128, 64, image::Rgba([20, 40, 80, 120])),
        animated: false,
        limited: false,
    };
    first_key.write(&pixels);
    second_key.write(&pixels);
    let reference = std::fs::read(&first_key.file).unwrap();
    assert_eq!(reference.len(), 40);
    assert_eq!(reference, std::fs::read(&second_key.file).unwrap());
    let images = std::fs::read_dir(&cache)
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|extension| extension == "jpg")
        })
        .count();
    assert_eq!(images, 3, "Two references must share one thumbnail blob");
    assert_eq!(first_key.read().unwrap().bgra, pixels.bgra);
    assert_eq!(second_key.read().unwrap().bgra, pixels.bgra);
    std::fs::write(&first, b"changed source with new tags").unwrap();
    assert!(!first_key.valid());
    assert!(second_key.read().is_some());
    let digest = blake3::Hash::from(<[u8; 32]>::try_from(&reference[8..]).unwrap());
    let blob = cache.join(format!("{}.jpg", digest.to_hex()));
    std::fs::write(&blob, b"corrupt blob").unwrap();
    assert!(second_key.read().is_none());
    second_key.write(&pixels);
    assert_eq!(second_key.read().unwrap().bgra, pixels.bgra);
    std::fs::remove_file(blob).unwrap();
    assert!(
        second_key.read().is_none(),
        "Quota eviction must become a cache miss"
    );
}

#[test]
fn a_cover_of_the_gallery_is_shared_too_and_leaves_the_one_of_the_grid() {
    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("cache");
    let songs = ["first.mp3", "second.mp3"].map(|name| root.path().join(name));
    let key = |song: &Path, detail| key_of(song, "grid-audio-cover-v2", detail, &cache);
    // Noise, heavier than what the grid allows itself.
    let bgra = RgbaImage::from_fn(512, 512, |x, y| {
        let value = blake3::hash(&[x.to_le_bytes(), y.to_le_bytes()].concat());
        image::Rgba([value.as_bytes()[0], value.as_bytes()[1], 0, 255])
    });
    let pixels = Pixels {
        bgra,
        animated: false,
        limited: false,
    };
    for song in &songs {
        std::fs::write(song, song.to_str().unwrap()).unwrap();
        key(song, Detail::WideColumn).unwrap().write(&pixels);
    }
    let weights: Vec<_> = std::fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.path().extension().is_some_and(|kind| kind == "jpg"))
        .map(|entry| entry.metadata().unwrap().len())
        .collect();
    let blobs: Vec<_> = weights.iter().filter(|weight| **weight != 40).collect();
    assert_eq!((weights.len(), blobs.len()), (3, 1), "{weights:?}");
    assert!(*blobs[0] > MAX_BYTES as u64);
    for song in &songs {
        let read = key(song, Detail::WideColumn).unwrap().read().unwrap();
        assert_eq!(read.bgra.dimensions(), (512, 512));
        assert!(key(song, Detail::Grid).unwrap().read().is_none());
    }
}
