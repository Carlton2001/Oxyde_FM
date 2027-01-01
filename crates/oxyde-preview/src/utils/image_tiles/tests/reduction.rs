use super::{is_opaque, level_region, mean, Region, Source};

fn picture(width: u32, height: u32, alpha: fn(u32, u32) -> u8) -> Vec<u8> {
    (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| {
                [
                    (x * 7 % 256) as u8,
                    (y * 5 % 256) as u8,
                    ((x + y) * 3 % 256) as u8,
                    alpha(x, y),
                ]
            })
        })
        .collect()
}

fn source(pixels: &[u8], width: u32, height: u32) -> Source<'_> {
    Source {
        pixels,
        width,
        height,
        opaque: is_opaque(pixels),
    }
}

fn whole(source: Source, level: u32) -> Vec<u8> {
    let region = Region {
        left: 0,
        top: 0,
        width: source.width.div_ceil(1 << level),
        height: source.height.div_ceil(1 << level),
    };
    level_region(source, level, region)
}

/// Every level pixel, the partial ones included, is the mean of its block.
#[test]
fn a_level_pixel_is_the_mean_of_its_block() {
    for alpha in [(|_, _| 255) as fn(u32, u32) -> u8, |x, y| {
        ((x * 11 + y * 13) % 256) as u8
    }] {
        let pixels = picture(203, 149, alpha);
        let source = source(&pixels, 203, 149);
        for level in 1..4 {
            let columns = 203u32.div_ceil(1 << level);
            for (index, pixel) in whole(source, level).as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (index as u32 % columns, index as u32 / columns);
                let expected = mean(source, 1 << level, x, y);
                // Rounding twice (two passes, premultiplication) costs a few units.
                // The color of an almost invisible pixel is not compared.
                let tolerance = if source.opaque { 2 } else { 6 };
                let first = if expected[3] < 48 { 3 } else { 0 };
                for channel in first..4 {
                    let gap = pixel[channel].abs_diff(expected[channel]);
                    assert!(
                        gap <= tolerance,
                        "level {level} at {x},{y} channel {channel}: {gap}"
                    );
                }
            }
        }
    }
}

#[test]
fn invisible_pixels_give_no_color() {
    // A red transparent pixel beside an opaque black one stays black, half opaque.
    let pixels = [0, 0, 255, 0, 0, 0, 0, 255];
    let reduced = whole(source(&pixels, 2, 1), 1);
    assert_eq!(&reduced[..3], &[0, 0, 0]);
    assert!(reduced[3].abs_diff(128) <= 1);
}

#[test]
fn edges_are_repeated_outside_the_picture() {
    let pixels = picture(5, 3, |_, _| 255);
    let region = Region {
        left: -1,
        top: -1,
        width: 7,
        height: 5,
    };
    let piece = level_region(source(&pixels, 5, 3), 0, region);
    for y in 0..5i64 {
        for x in 0..7i64 {
            let (sx, sy) = ((x - 1).clamp(0, 4), (y - 1).clamp(0, 2));
            assert_eq!(
                piece[(y * 7 + x) as usize * 4..][..4],
                pixels[(sy * 5 + sx) as usize * 4..][..4]
            );
        }
    }
}

#[test]
fn a_picture_one_pixel_high_reduces() {
    let pixels = picture(4097, 1, |_, _| 255);
    assert_eq!(whole(source(&pixels, 4097, 1), 3).len(), 513 * 4);
}
