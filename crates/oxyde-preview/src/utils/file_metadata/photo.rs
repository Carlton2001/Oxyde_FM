//! EXIF of photos, RAW files included, and the size of the image as displayed.
use super::{date, decimal, video, xmp, FileMetadata, MAX_SOURCE};
use exif::{Context, Exif, Field, In, Reader, Tag, Value};
use image::ImageDecoder;
use std::io::{self, BufRead, BufReader, Read, Seek};

/// Where Windows and cameras keep the stars, and Adobe the XMP packet, in TIFF files.
const RATING: Tag = Tag(Context::Tiff, 0x4746);
const PACKET: Tag = Tag(Context::Tiff, 700);
const REDUCED: Tag = Tag(Context::Tiff, 0xfe);

/// `preview` when the source is the JPEG inside a RAW file: its size is not the photo's.
pub(super) fn read<R: BufRead + Seek>(
    data: &mut FileMetadata,
    input: &mut R,
    preview: bool,
) -> io::Result<()> {
    let mut head = [0; 4];
    let count = input.read(&mut head)?;
    input.rewind()?;
    // Panasonic and Olympus write TIFF under their own mark.
    let raw = matches!(
        &head,
        [b'I', b'I', 0x55, 0] | [b'I', b'I', b'R', b'O' | b'S'] | [b'M', b'M', b'O', b'R']
    );
    let tiff = raw || matches!(&head, b"II*\0" | b"MM\0*");
    let parsed = if tiff && count == head.len() {
        let mut bytes = Vec::new();
        input.by_ref().take(MAX_SOURCE).read_to_end(&mut bytes)?;
        if raw {
            let mark: [u8; 2] = if head[0] == b'I' { [42, 0] } else { [0, 42] };
            bytes[2..4].copy_from_slice(&mark);
        }
        tolerant(bytes)
    } else {
        Reader::new()
            .continue_on_error(true)
            .read_from_container(input)
            .or_else(|error| error.distill_partial_result(|_| {}))
            .ok()
    };
    let mut rotated = false;
    let mut size = None;
    let mut reduced = raw || preview;
    if let Some(exif) = &parsed {
        data.known = true;
        fields(data, &|tag| exif.get_field(tag, In::PRIMARY));
        rotated = matches!(number(exif, Tag::Orientation), Some(5..=8));
        size = number(exif, Tag::PixelXDimension).zip(number(exif, Tag::PixelYDimension));
        // The first image of many RAW files is a thumbnail.
        reduced |= number(exif, REDUCED).is_some_and(|kind| kind & 1 == 1);
        if let Some(Field {
            value: Value::Byte(packet) | Value::Undefined(packet, _),
            ..
        }) = exif.get_field(PACKET, In::PRIMARY)
        {
            xmp::read(data, packet);
        }
    }
    drop(parsed);
    input.rewind()?;
    let decoder = image::ImageReader::new(BufReader::new(input))
        .with_guessed_format()?
        .into_decoder();
    if let Ok(mut decoder) = decoder {
        data.known = true;
        if let Ok(Some(packet)) = decoder.xmp_metadata() {
            xmp::read(data, &packet);
        }
        if !reduced {
            size = Some(decoder.dimensions());
        }
    }
    if let Some((width, height)) = size {
        if rotated {
            data.add_size(height, width);
        } else {
            data.add_size(width, height);
        }
    }
    Ok(())
}

/// Canon's CR3 keeps each directory of its EXIF in a box of its own.
pub(super) fn cr3<R: Read + Seek>(data: &mut FileMetadata, input: &mut R, length: u64) -> bool {
    let boxes = video::canon_directories(input, length);
    let parsed: Vec<_> = boxes.into_iter().filter_map(tolerant).collect();
    // Read alone, the EXIF directory's tags come out as those of a main directory.
    fields(data, &|tag| {
        parsed.iter().find_map(|exif| {
            exif.get_field(tag, In::PRIMARY)
                .or_else(|| exif.get_field(Tag(Context::Tiff, tag.number()), In::PRIMARY))
        })
    });
    !parsed.is_empty()
}

fn tolerant(bytes: Vec<u8>) -> Option<Exif> {
    Reader::new()
        .continue_on_error(true)
        .read_raw(bytes)
        .or_else(|error| error.distill_partial_result(|_| {}))
        .ok()
}

fn number(exif: &Exif, tag: Tag) -> Option<u32> {
    exif.get_field(tag, In::PRIMARY)?.value.get_uint(0)
}

fn fields<'a>(data: &mut FileMetadata, get: &dyn Fn(Tag) -> Option<&'a Field>) {
    let text = |tag| match &get(tag)?.value {
        Value::Ascii(values) => values
            .first()
            .map(|value| String::from_utf8_lossy(value).into_owned()),
        _ => None,
    };
    let rational = |tag| match &get(tag)?.value {
        Value::Rational(values) => values
            .first()
            .filter(|value| value.num > 0 && value.denom > 0)
            .copied(),
        _ => None,
    };
    if let Some(taken) = text(Tag::DateTimeOriginal).and_then(|value| date(&value)) {
        data.add("taken", &taken);
    }
    for (tag, name) in [
        (Tag::Make, "make"),
        (Tag::Model, "model"),
        (Tag::LensModel, "lens"),
        (Tag::Artist, "author"),
        (Tag::Copyright, "copyright"),
    ] {
        if let Some(value) = text(tag) {
            data.add(name, &value);
        }
    }
    let count = |tag: Tag| get(tag)?.value.get_uint(0);
    if let Some(iso) = count(Tag::PhotographicSensitivity).filter(|iso| *iso > 0) {
        data.add("iso", &iso.to_string());
    }
    if let Some(stars) = count(RATING).filter(|stars| (1..=5).contains(stars)) {
        data.add("rating", &stars.to_string());
    }
    if let Some(focal) = rational(Tag::FocalLength) {
        data.add("focal", &decimal(focal.to_f64()));
    }
    if let Some(aperture) = rational(Tag::FNumber) {
        data.add("aperture", &decimal(aperture.to_f64()));
    }
    if let Some(exposure) = rational(Tag::ExposureTime) {
        let seconds = exposure.to_f64();
        let value = if seconds >= 0.3 {
            decimal(seconds)
        } else {
            format!("1/{}", (1. / seconds).round() as u64)
        };
        data.add("exposure", &value);
    }
}
