//! Adapter for the thumbnail modes of the application and its preview worker.
use crate::platform::{ThumbnailReaders, READERS};
use oxyde_preview::thumbnails;

pub(crate) fn install() {
    assert!(
        READERS
            .set(ThumbnailReaders {
                decode: thumbnails::decode_thumbnail_image,
                limit_error: thumbnails::encoded_thumbnail_limit_error,
                office: thumbnails::get_office_thumbnail_uncached,
                text: thumbnails::get_office_text_preview_local,
            })
            .is_ok(),
        "thumbnail readers already installed"
    );
}
