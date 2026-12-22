//! Adapter for the thumbnail modes of the application and its preview worker, installed
//! once by the binary after the platform.
use oxyde_platform_api::platform::{install_thumbnail_readers, ThumbnailReaders};
use oxyde_preview::thumbnails;

pub fn install() {
    install_thumbnail_readers::<image::DynamicImage, image::RgbaImage, image::ImageFormat>(
        ThumbnailReaders {
            decode: thumbnails::decode_thumbnail_image,
            limit_error: thumbnails::encoded_thumbnail_limit_error,
            office: thumbnails::get_office_thumbnail_uncached,
            text: thumbnails::get_office_text_preview_local,
        },
    );
}
