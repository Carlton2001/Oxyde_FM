use super::super::POLICY;
use super::super::{decode as decode_any, DecodedImage};
use super::*;

// Four quarters: red and green above, blue and white below. Coded with heifer-hevc-enc.
/// 96 x 64, one picture, to be turned a quarter to the left.
const TURNED: &[u8] = include_bytes!("heif/turned.heic");
/// 2560 x 1920 in tiles, with a thumbnail of 320 x 240, as an iPhone writes them.
const TILES: &[u8] = include_bytes!("heif/tiles.heic");
/// The same to be turned to the left, but not its thumbnail.
const TILES_TURNED: &[u8] = include_bytes!("heif/tiles_turned.heic");

const RED: [u8; 3] = [230, 30, 30];
const GREEN: [u8; 3] = [30, 200, 30];
const BLUE: [u8; 3] = [30, 30, 230];
const WHITE: [u8; 3] = [240, 240, 240];

fn shown(data: &[u8], side: u32) -> Result<DecodedImage, PreviewError> {
    let policy = Policy {
        output_side: side,
        ..POLICY
    };
    decode_any(data, policy, &|_, _| {
        Err(PreviewError::Decode("read as an SVG".into()))
    })
}

/// The size of the image and the color at the middle of its quarters, from left to right.
fn quarters(data: &[u8], side: u32) -> ((u32, u32), [[u8; 3]; 4]) {
    let decoded = shown(data, side).unwrap();
    assert_eq!(decoded.frames.len(), 1);
    let image = decoded.frames[0].buffer();
    let (width, height) = image.dimensions();
    let at = |x, y| {
        let [blue, green, red, alpha] = image.get_pixel(x * width / 4, y * height / 4).0;
        assert_eq!(alpha, 255);
        [red, green, blue]
    };
    ((width, height), [at(1, 1), at(3, 1), at(1, 3), at(3, 3)])
}

fn assert_shown(data: &[u8], side: u32, size: (u32, u32), colors: [[u8; 3]; 4]) {
    let (found, quarters) = quarters(data, side);
    assert_eq!(found, size);
    for (found, expected) in quarters.iter().zip(colors) {
        let near = |(a, b): (&u8, u8)| a.abs_diff(b) <= 8;
        assert!(
            found.iter().zip(expected).all(near),
            "{found:?}, {expected:?}"
        );
    }
}

#[test]
fn a_heic_photo_is_shown_upright_at_every_size() {
    let upright = [RED, GREEN, BLUE, WHITE];
    let turned = [GREEN, WHITE, RED, BLUE];
    assert_shown(TURNED, 1024, (64, 96), turned);
    for (side, size) in [
        (128, (128, 96)),
        (1024, (1024, 768)),
        (2048, (2048, 1536)),
        (16384, (2560, 1920)),
    ] {
        assert_shown(TILES, side, size, upright);
        assert_shown(TILES_TURNED, side, (size.1, size.0), turned);
    }
}

#[test]
fn the_thumbnail_in_a_photo_is_used_when_it_shows_the_same() {
    let kept = |data: &[u8], side| {
        let info = heifer::read_info(data).unwrap();
        kept_thumbnail(data, (info.width, info.height), side, &Options::new())
            .map(|kept| (kept.width, kept.height))
    };
    assert_eq!(kept(TILES, 128), Some((320, 240)));
    assert_eq!(kept(TILES, 512), None);
    assert_eq!(kept(TILES_TURNED, 128), None);
    assert_eq!(kept(TURNED, 128), None);
}

#[test]
fn a_heic_photo_that_cannot_be_decoded_is_refused() {
    let policy = Policy {
        source_bytes: 4 * 2560 * 1919,
        ..POLICY
    };
    assert!(matches!(decode(TILES, policy), Err(PreviewError::Limit(_))));
    // The end of what an iPhone converts and does not finish is filled with zeros.
    let mut unfinished = TILES.to_vec();
    unfinished[TILES.len() / 2..].fill(0);
    let other = b"\0\0\0\x18ftypqt  \0\0\0\0";
    for data in [&unfinished, &TILES[..200], &other[..]] {
        assert!(matches!(
            shown(data, 1024),
            Err(PreviewError::Decode(error)) if error != "read as an SVG"
        ));
    }
}
