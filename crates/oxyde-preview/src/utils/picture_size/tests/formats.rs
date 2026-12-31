use super::read;
use image::{DynamicImage, ImageFormat};
use std::io::Cursor;

fn encoded(format: ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(300, 200)
        .write_to(&mut bytes, format)
        .unwrap();
    bytes.into_inner()
}

fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    read(&mut Cursor::new(bytes))
}

#[test]
fn common_formats_give_their_size() {
    for format in [
        ImageFormat::Jpeg,
        ImageFormat::Png,
        ImageFormat::Gif,
        ImageFormat::Bmp,
        ImageFormat::WebP,
    ] {
        assert_eq!(size(&encoded(format)), Some((300, 200)), "{format:?}");
    }
    assert_eq!(size(&encoded(ImageFormat::Tiff)), None);
}

/// An EXIF segment that only tells how to turn the picture.
fn oriented(orientation: u8, little: bool) -> Vec<u8> {
    let mut exif = b"Exif\0\0".to_vec();
    if little {
        exif.extend(b"II\x2a\0\x08\0\0\0\x01\0");
        exif.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, orientation, 0, 0, 0]);
    } else {
        exif.extend(b"MM\0\x2a\0\0\0\x08\0\x01");
        exif.extend([0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0]);
    }
    let mut segment = vec![0xff, 0xe1];
    segment.extend((exif.len() as u16 + 2).to_be_bytes());
    segment.extend(exif);
    let mut bytes = encoded(ImageFormat::Jpeg);
    bytes.splice(2..2, segment);
    bytes
}

#[test]
fn a_photo_held_upright_is_taller_than_wide() {
    for little in [true, false] {
        for (orientation, expected) in [
            (1, (300, 200)),
            (3, (300, 200)),
            (6, (200, 300)),
            (8, (200, 300)),
        ] {
            assert_eq!(size(&oriented(orientation, little)), Some(expected));
        }
    }
}

#[test]
fn heif_photos_give_their_whole_size_turned_as_asked() {
    for name in ["tiles", "turned", "tiles_turned"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/utils/image_preview_decode/tests/heif")
            .join(format!("{name}.heic"));
        let bytes = std::fs::read(path).unwrap();
        let decoded = heifer::decode(&bytes).unwrap();
        let expected = (decoded.width as u32, decoded.height as u32);
        assert_eq!(size(&bytes), Some(expected), "{name}");
    }
}

fn atom(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut bytes = (content.len() as u32 + 8).to_be_bytes().to_vec();
    bytes.extend(name);
    bytes.extend(content);
    bytes
}

#[test]
fn a_video_gives_the_size_of_its_picture() {
    let track = |width: u32, height: u32, quarter: bool| {
        let mut header = vec![0; 84];
        header[if quarter { 44 } else { 40 }..][..4].copy_from_slice(&0x1_0000u32.to_be_bytes());
        header[76..80].copy_from_slice(&(width << 16).to_be_bytes());
        header[80..84].copy_from_slice(&(height << 16).to_be_bytes());
        atom(b"trak", &atom(b"tkhd", &header))
    };
    for (quarter, expected) in [(false, (1920, 1080)), (true, (1080, 1920))] {
        let mut tracks = track(0, 0, false);
        tracks.extend(track(1920, 1080, quarter));
        let mut bytes = atom(b"ftyp", b"isom\0\0\0\0");
        bytes.extend(atom(b"mdat", &[0; 5000]));
        bytes.extend(atom(b"moov", &tracks));
        assert_eq!(size(&bytes), Some(expected));
    }
}

#[test]
fn damaged_headers_end_without_an_answer() {
    assert_eq!(size(b""), None);
    assert_eq!(size(b"\xff\xd8\xff"), None);
    assert_eq!(size(b"plain text, no picture in it at all"), None);
    // A segment that leads nowhere, and boxes that hold themselves.
    assert_eq!(size(b"\xff\xd8\xff\xe0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"), None);
    assert_eq!(size(&atom(b"ftyp", &[0; 64])), None);
    for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
        let bytes = encoded(format);
        for end in 0..bytes.len().min(64) {
            size(&bytes[..end]);
        }
    }
}
