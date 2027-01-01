use super::*;

#[test]
fn fitting_an_rgba_preview_reuses_its_allocation_and_converts_to_bgra() {
    let pixels = RgbaImage::from_pixel(512, 256, image::Rgba([10, 20, 30, 128]));
    let allocation = pixels.as_raw().as_ptr();
    let fitted = fitted_bgra(DynamicImage::ImageRgba8(pixels), POLICY);
    assert_eq!(fitted.as_raw().as_ptr(), allocation);
    assert_eq!(fitted.dimensions(), (512, 256));
    assert_eq!(fitted.get_pixel(0, 0).0, [30, 20, 10, 128]);
}

#[test]
fn reducing_a_large_source_keeps_only_a_new_small_pixel_buffer() {
    let pixels = RgbaImage::from_pixel(2048, 1024, image::Rgba([10, 20, 30, 128]));
    let allocation = pixels.as_raw().as_ptr();
    let fitted = fitted_bgra(DynamicImage::ImageRgba8(pixels), POLICY);
    assert_ne!(fitted.as_raw().as_ptr(), allocation);
    assert_eq!(fitted.dimensions(), (1024, 512));
    assert_eq!(fitted.as_raw().len(), 2 * 1024 * 1024);
    assert_eq!(fitted.get_pixel(512, 256).0, [30, 20, 10, 128]);
}

#[test]
fn a_damaged_animation_keeps_the_frames_read_before_the_damage() {
    let frame = || {
        Ok(Frame::new(RgbaImage::from_pixel(
            4,
            4,
            image::Rgba([1, 2, 3, 255]),
        )))
    };
    let damage = || {
        Err(image::ImageError::IoError(std::io::Error::from(
            std::io::ErrorKind::UnexpectedEof,
        )))
    };
    let (frames, _) = collect_frames(vec![frame(), frame(), damage()].into_iter(), POLICY).unwrap();
    assert_eq!(frames.len(), 2);
    assert!(collect_frames(vec![damage()].into_iter(), POLICY).is_err());
}

/// Each kind of pixel a decoder returns, reduced as `image` does it when opaque.
#[test]
fn reductions_match_the_reference() {
    let source = RgbaImage::from_fn(1200, 701, |x, y| {
        let wave = ((x as f32 / 37.0).sin() * (y as f32 / 23.0).cos() * 120.0 + 128.0) as u8;
        image::Rgba([wave, (x / 5) as u8, (y / 3) as u8, 255])
    });
    let source = DynamicImage::ImageRgba8(source);
    for image in [
        source.clone(),
        DynamicImage::ImageRgb8(source.to_rgb8()),
        DynamicImage::ImageLuma8(source.to_luma8()),
        DynamicImage::ImageLumaA8(source.to_luma_alpha8()),
        DynamicImage::ImageRgb16(source.to_rgb16()),
        DynamicImage::ImageRgba16(source.to_rgba16()),
        DynamicImage::ImageRgb32F(source.to_rgb32f()),
        DynamicImage::ImageRgba32F(source.to_rgba32f()),
    ] {
        let color = image.color();
        for (side, filter) in [
            (128, image::imageops::FilterType::Triangle),
            (1024, image::imageops::FilterType::Gaussian),
        ] {
            let expected = image.resize(side, side, filter).to_rgba8();
            let reduced = reduce(image.clone(), side).to_rgba8();
            assert_eq!(reduced.dimensions(), expected.dimensions(), "{color:?}");
            let difference = reduced
                .as_raw()
                .iter()
                .zip(expected.as_raw())
                .map(|(left, right)| left.abs_diff(*right))
                .max();
            assert!(difference <= Some(1), "{color:?} {side}: {difference:?}");
        }
    }
}

#[test]
fn a_thin_source_keeps_at_least_one_pixel_and_transparency_does_not_darken_colors() {
    let line = DynamicImage::new_rgb8(5000, 3);
    let reduced = reduce(line, 128);
    assert_eq!((reduced.width(), reduced.height()), (128, 1));
    // Transparent black beside opaque red: the edge stays red, only less opaque.
    let edge = RgbaImage::from_fn(1280, 1280, |x, _| {
        if x < 635 {
            image::Rgba([255, 0, 0, 255])
        } else {
            image::Rgba([0, 0, 0, 0])
        }
    });
    for side in [128, 1024] {
        for pixel in reduce(DynamicImage::ImageRgba8(edge.clone()), side)
            .to_rgba8()
            .pixels()
        {
            assert!(pixel.0[3] == 0 || pixel.0[0] >= 250, "{side}: {pixel:?}");
        }
    }
}

/// A picture as a decoder gives it, with the orientation its file tells.
struct Oriented(DynamicImage, image::metadata::Orientation);

impl ImageDecoder for Oriented {
    fn dimensions(&self) -> (u32, u32) {
        (self.0.width(), self.0.height())
    }

    fn color_type(&self) -> image::ColorType {
        self.0.color()
    }

    fn orientation(&mut self) -> image::ImageResult<image::metadata::Orientation> {
        Ok(self.1)
    }

    fn read_image(self, buffer: &mut [u8]) -> image::ImageResult<()> {
        buffer.copy_from_slice(self.0.as_bytes());
        Ok(())
    }

    fn read_image_boxed(self: Box<Self>, buffer: &mut [u8]) -> image::ImageResult<()> {
        (*self).read_image(buffer)
    }
}

#[test]
fn a_reduced_photo_is_turned_as_the_whole_one_would_be() {
    for (width, height) in [(2400, 1801), (1100, 2999), (600, 400)] {
        // Four quarters of different colors, with some detail.
        let source = DynamicImage::ImageRgb8(image::RgbImage::from_fn(width, height, |x, y| {
            let side = |right: bool| if right { 220 } else { 30 };
            let wave = ((x as f32 / 31.0).sin() * (y as f32 / 17.0).cos() * 90.0 + 128.0) as u8;
            image::Rgb([side(x > width / 2), side(y > height / 2), wave])
        }));
        for exif in 1..=8 {
            let orientation = image::metadata::Orientation::from_exif(exif).unwrap();
            let mut whole = source.clone();
            whole.apply_orientation(orientation);
            let expected = fitted_bgra(whole, POLICY);
            let decoder = Oriented(source.clone(), orientation);
            let frame = static_image(decoder, POLICY).unwrap().remove(0);
            assert_eq!(frame.buffer().dimensions(), expected.dimensions(), "{exif}");
            let pairs = frame.buffer().as_raw().iter().zip(expected.as_raw());
            let difference = pairs.map(|(left, right)| left.abs_diff(*right)).max();
            assert!(difference <= Some(2), "{exif}: {difference:?}");
        }
    }
}
