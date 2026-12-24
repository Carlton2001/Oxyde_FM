use super::{png, vector_size, Picture};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use std::sync::Arc;

fn picture(frames: &[&[u8]], width: u32, natural: Option<(u32, u32)>) -> Picture {
    let frames: Vec<_> = frames
        .iter()
        .map(|bgra| {
            let height = bgra.len() as u32 / 4 / width;
            Frame::new(RgbaImage::from_raw(width, height, bgra.to_vec()).unwrap())
        })
        .collect();
    Picture {
        frame: frames.len() - 1,
        image: Arc::new(RenderImage::new(frames)),
        natural,
    }
}

fn encoded(picture: &Picture) -> image::DynamicImage {
    let file = png(&picture.pixels().unwrap()).unwrap();
    image::load_from_memory_with_format(&file, image::ImageFormat::Png).unwrap()
}

#[test]
fn an_opaque_image_becomes_an_rgb_png() {
    let image = encoded(&picture(&[&[10, 20, 30, 255, 40, 50, 60, 255]], 2, None));
    assert!(!image.color().has_alpha());
    assert_eq!(image.to_rgb8().into_raw(), [30, 20, 10, 60, 50, 40]);
}

#[test]
fn transparency_and_the_shown_frame_are_kept() {
    let image = encoded(&picture(&[&[1, 2, 3, 255], &[10, 20, 30, 128]], 1, None));
    assert_eq!(image.to_rgba8().into_raw(), [30, 20, 10, 128]);
}

#[test]
fn a_vector_is_copied_at_its_size_or_large_enough_to_be_useful() {
    assert_eq!(vector_size((4096, 2048), (24, 12)), Some((1024, 512)));
    assert_eq!(vector_size((4096, 2048), (2000, 1000)), Some((2000, 1000)));
    assert_eq!(vector_size((4096, 2048), (8000, 4000)), None);
    let raster = vec![255; 2048 * 4];
    let pixels = picture(&[&raster], 2048, Some((24, 1)));
    let pixels = pixels.pixels().unwrap();
    assert_eq!((pixels.width, pixels.height), (1024, 1));
    assert_eq!(pixels.bgra.len(), 4096);
}
