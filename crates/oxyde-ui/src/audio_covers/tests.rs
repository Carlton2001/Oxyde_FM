use super::{Cache, Pool};
use crate::preview_disk::Detail;
use gpui::RenderImage;
use std::sync::{Arc, Mutex, OnceLock};

/// The cover cache of the running test. Tests share a process: with one cache, a
/// neighbour's lock or invalidation shows through `may_have_cached` and `load_grid`.
pub(super) struct TestCache;
pub(super) static CACHE: TestCache = TestCache;

impl std::ops::Deref for TestCache {
    type Target = OnceLock<Mutex<Cache>>;

    fn deref(&self) -> &Self::Target {
        thread_local! {
            static LOCAL: &'static OnceLock<Mutex<Cache>> = Box::leak(Box::default());
        }
        LOCAL.with(|cache| *cache)
    }
}

impl Pool {
    fn share_hashed(&mut self, image: Arc<RenderImage>) -> Arc<RenderImage> {
        self.share(super::pixels_key(&image), image)
    }
}

fn image(width: u32, height: u32, color: [u8; 4]) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(
        image::RgbaImage::from_pixel(width, height, image::Rgba(color)),
    )]))
}

#[test]
fn grid_cache_reuses_disk_pixels_beyond_32_cards_and_checks_revisions() {
    let root = tempfile::tempdir().unwrap();
    let mut first = None;
    for index in 0..64 {
        let path = root.path().join(format!("{index}.mp3"));
        std::fs::write(&path, b"audio revision").unwrap();
        let path = path.to_str().unwrap();
        let pixels = super::load_grid(path, Detail::Grid, None, || {
            Ok(image(128, 64, [20, 40, 80, 255]))
        })
        .unwrap();
        if index == 0 {
            first = Some((path.to_owned(), pixels));
        }
    }
    let (path, original) = first.unwrap();
    let stamp =
        oxyde_platform_api::models::FileStamp::from_metadata(&std::fs::metadata(&path).unwrap())
            .unwrap();
    let cached = super::load_grid(&path, Detail::Grid, Some(&stamp), || {
        panic!("Must not reload the disk thumbnail")
    })
    .unwrap();
    assert!(Arc::ptr_eq(&original, &cached));
    std::fs::write(&path, b"different revision with new cover").unwrap();
    assert!(
        super::load_grid(&path, Detail::Grid, Some(&stamp), || panic!(
            "Stale listing must be rejected"
        ))
        .is_err()
    );
    let updated = super::load_grid(&path, Detail::Grid, None, || {
        Ok(image(128, 64, [80, 40, 20, 255]))
    })
    .unwrap();
    assert!(!Arc::ptr_eq(&original, &updated));
    super::invalidate(&path);
    let invalidated = super::load_grid(&path, Detail::Grid, None, || {
        Err("Reload required".to_owned())
    });
    assert_eq!(invalidated.unwrap_err(), "Reload required");
}

#[test]
fn hover_cache_reuses_valid_covers_and_keeps_its_quota_separate_from_grid() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("hover.mp3");
    std::fs::write(&path, b"first revision").unwrap();
    let path = path.to_str().unwrap();
    assert!(!super::may_have_cached(path));
    let original =
        super::with_cache(path, None, None, || Ok(image(512, 256, [1, 2, 3, 255]))).unwrap();
    assert!(super::may_have_cached(path));
    for index in 0..64 {
        let grid = root.path().join(format!("grid-{index}.mp3"));
        std::fs::write(&grid, b"source").unwrap();
        super::load_grid(grid.to_str().unwrap(), Detail::Grid, None, || {
            Ok(image(128, 64, [1, 2, 3, 255]))
        })
        .unwrap();
    }
    let hit = super::with_cache(path, None, None, || {
        panic!("Hover must not extract the cover again")
    })
    .unwrap();
    assert!(Arc::ptr_eq(&original, &hit));
    std::fs::write(path, b"changed revision").unwrap();
    let changed =
        super::with_cache(path, None, None, || Ok(image(512, 256, [3, 2, 1, 255]))).unwrap();
    assert!(!Arc::ptr_eq(&original, &changed));
    super::invalidate(path);
    assert!(!super::may_have_cached(path));
}

#[test]
fn a_cover_is_kept_apart_for_each_detail_within_its_own_quota() {
    let root = tempfile::tempdir().unwrap();
    let song = |index: usize| {
        let path = root.path().join(format!("{index}.mp3"));
        std::fs::write(&path, b"source").unwrap();
        path.to_str().unwrap().to_owned()
    };
    let first = song(0);
    let small = super::load_grid(&first, Detail::Grid, None, || {
        Ok(image(128, 128, [9, 8, 7, 255]))
    });
    let wide = super::load_grid(&first, Detail::WideColumn, None, || {
        Ok(image(512, 512, [9, 8, 7, 255]))
    });
    assert_eq!(wide.unwrap().size(0).width.0, 512);
    for index in 1..=super::quota(Some(Detail::WideColumn)) {
        super::load_grid(&song(index), Detail::WideColumn, None, || {
            Ok(image(512, 512, [index as u8, 0, 0, 255]))
        })
        .unwrap();
    }
    let kept = super::load_grid(&first, Detail::Grid, None, || panic!("Still kept"));
    assert!(Arc::ptr_eq(&small.unwrap(), &kept.unwrap()));
    let gone = super::load_grid(&first, Detail::WideColumn, None, || Err("Again".to_owned()));
    assert_eq!(gone.unwrap_err(), "Again");
}

#[test]
fn identical_covers_share_pixels_but_different_colors_or_dimensions_do_not() {
    let mut pool = Pool::default();
    let first = pool.share_hashed(image(2, 1, [10, 20, 30, 255]));
    let duplicate = pool.share_hashed(image(2, 1, [10, 20, 30, 255]));
    assert!(Arc::ptr_eq(&first, &duplicate));
    assert!(!Arc::ptr_eq(
        &first,
        &pool.share_hashed(image(2, 1, [30, 20, 10, 255]))
    ));
    assert!(!Arc::ptr_eq(
        &first,
        &pool.share_hashed(image(1, 2, [10, 20, 30, 255]))
    ));
    let weak = Arc::downgrade(&first);
    drop(first);
    drop(duplicate);
    assert!(
        weak.upgrade().is_none(),
        "The content pool must not own images"
    );
}

#[test]
fn a_full_pool_sweeps_dropped_covers_before_refusing_a_new_one() {
    let mut pool = Pool::default();
    for index in 0..super::MAX_SHARED as u32 {
        drop(pool.share_hashed(image(1, 1, index.to_le_bytes())));
    }
    let kept = pool.share_hashed(image(2, 2, [1, 2, 3, 4]));
    assert!(Arc::ptr_eq(
        &kept,
        &pool.share_hashed(image(2, 2, [1, 2, 3, 4]))
    ));
}
