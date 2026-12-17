use super::*;
use std::io::Write;

fn read_bytes(bytes: &[u8]) -> FileMetadata {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    file.rewind().unwrap();
    read(file).unwrap()
}

fn exif(fields: &[(exif::Tag, exif::Value)]) -> Vec<u8> {
    let fields: Vec<_> = fields
        .iter()
        .map(|(tag, value)| exif::Field {
            tag: *tag,
            ifd_num: exif::In::PRIMARY,
            value: value.clone(),
        })
        .collect();
    let mut writer = exif::experimental::Writer::new();
    for field in &fields {
        writer.push_field(field);
    }
    let mut bytes = io::Cursor::new(Vec::new());
    writer.write(&mut bytes, false).unwrap();
    bytes.into_inner()
}

fn camera() -> Vec<u8> {
    use exif::{Rational, Tag, Value};
    let text = |text: &str| Value::Ascii(vec![text.as_bytes().to_vec()]);
    let ratio = |num, denom| Value::Rational(vec![Rational { num, denom }]);
    exif(&[
        (Tag::Make, text("NIKON")),
        (Tag::Orientation, Value::Short(vec![6])),
        (Tag::DateTimeOriginal, text("2025:08:14 18:32:04")),
        (Tag::FNumber, ratio(28, 10)),
        (Tag::ExposureTime, ratio(10, 2500)),
        (Tag::PhotographicSensitivity, Value::Short(vec![400])),
        (Tag::PixelXDimension, Value::Long(vec![6000])),
        (Tag::PixelYDimension, Value::Long(vec![4000])),
    ])
}

#[test]
fn a_photo_gives_its_settings_and_its_displayed_size() {
    let mut jpeg = io::Cursor::new(Vec::new());
    image::RgbImage::new(30, 20)
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .unwrap();
    let jpeg = jpeg.into_inner();
    let mut segment = b"Exif\0\0".to_vec();
    segment.extend(camera());
    let mut bytes = jpeg[..2].to_vec();
    bytes.extend([0xff, 0xe1]);
    bytes.extend((segment.len() as u16 + 2).to_be_bytes());
    bytes.extend(segment);
    bytes.extend(&jpeg[2..]);
    let data = read_bytes(&bytes);
    assert!(data.known);
    for (name, value) in [
        ("taken", "2025-08-14 18:32:04"),
        ("make", "NIKON"),
        ("iso", "400"),
        ("aperture", "2.8"),
        ("exposure", "1/250"),
        ("dimensions", "20x30"),
        ("orientation", "Portrait"),
    ] {
        assert_eq!(data.get(name), Some(value), "{name}");
    }
}

#[test]
fn a_raw_file_is_not_measured_by_its_thumbnail() {
    let mut bytes = camera();
    // Panasonic's mark over the same structure.
    let little = bytes[0] == b'I';
    if !little {
        bytes[..4].copy_from_slice(b"MMOR");
    }
    let data = read_bytes(&bytes);
    assert_eq!(data.get("dimensions"), Some("4000x6000"));
    assert_eq!(data.get("megapixels"), Some("24"));
}

#[test]
fn a_sidecar_gives_its_properties_by_namespace() {
    let data = read_bytes(
        br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF
        xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description
        xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:exif="http://ns.adobe.com/exif/1.0/"
        xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:other="urn:other"
        xmp:Rating="4" exif:DateTimeOriginal="2025-08-14T18:32:04.12+02:00" other:title="no">
        <dc:title><rdf:Alt><rdf:li>Port</rdf:li><rdf:li>Harbour</rdf:li></rdf:Alt></dc:title>
        <dc:subject><rdf:Bag><rdf:li>mer</rdf:li><rdf:li>ciel</rdf:li></rdf:Bag></dc:subject>
        </rdf:Description></rdf:RDF></x:xmpmeta>"#,
    );
    assert!(data.known);
    assert_eq!(data.get("rating"), Some("4"));
    assert_eq!(data.get("taken"), Some("2025-08-14 18:32:04"));
    assert_eq!(data.get("title"), Some("Port"));
    assert_eq!(data.get("keywords"), Some("mer, ciel"));
    assert!(!read_bytes(b"<svg xmlns='http://www.w3.org/2000/svg'/>").known);
}

fn atom(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut bytes = (content.len() as u32 + 8).to_be_bytes().to_vec();
    bytes.extend(name);
    bytes.extend(content);
    bytes
}

#[test]
fn an_upright_video_gives_its_size_duration_and_date() {
    let mut header = vec![0; 100];
    // 2025-08-14 16:32:04 UTC, counted from 1904.
    header[4..8].copy_from_slice(&(1_755_189_124u32 + 2_082_844_800).to_be_bytes());
    header[12..16].copy_from_slice(&1000u32.to_be_bytes());
    header[16..20].copy_from_slice(&62_400u32.to_be_bytes());
    let mut track = vec![0; 84];
    track[44..48].copy_from_slice(&0x1_0000u32.to_be_bytes());
    track[76..80].copy_from_slice(&(1920u32 << 16).to_be_bytes());
    track[80..84].copy_from_slice(&(1080u32 << 16).to_be_bytes());
    let mut movie = atom(b"mvhd", &header);
    movie.extend(atom(b"trak", &atom(b"tkhd", &track)));
    let mut bytes = atom(b"ftyp", b"isom\0\0\0\0");
    bytes.extend(atom(b"moov", &movie));
    let data = read_bytes(&bytes);
    assert_eq!(data.get("duration"), Some("62"));
    assert_eq!(data.get("dimensions"), Some("1080x1920"));
    assert_eq!(data.get("taken_utc"), Some("2025-08-14 16:32:04"));
}

#[test]
fn matroska_headers_stop_at_the_first_cluster() {
    let element = |id: &[u8], content: &[u8]| {
        let mut bytes = id.to_vec();
        bytes.push(0x80 | content.len() as u8);
        bytes.extend(content);
        bytes
    };
    let info = element(&[0x44, 0x89], &2500f32.to_be_bytes());
    let mut size = element(&[0xb0], &[7, 128]);
    size.extend(element(&[0xba], &[4, 56]));
    let mut segment = element(&[0x15, 0x49, 0xa9, 0x66], &info);
    let video = element(&[0xae], &element(&[0xe0], &size));
    segment.extend(element(&[0x16, 0x54, 0xae, 0x6b], &video));
    segment.extend(element(&[0x1f, 0x43, 0xb6, 0x75], b"frames"));
    let mut bytes = element(&[0x1a, 0x45, 0xdf, 0xa3], &[]);
    bytes.extend(element(&[0x18, 0x53, 0x80, 0x67], &segment));
    let data = read_bytes(&bytes);
    assert!(data.known);
    assert_eq!(data.get("duration"), Some("3"));
    assert_eq!(data.get("dimensions"), Some("1920x1080"));
}

#[test]
fn documents_give_their_properties() {
    let mut archive = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    archive.start_file("docProps/core.xml", options).unwrap();
    archive
        .write_all(
            br#"<c xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Bilan</dc:title>
            <dc:creator>L. Martin</dc:creator></c>"#,
        )
        .unwrap();
    archive.start_file("docProps/app.xml", options).unwrap();
    archive
        .write_all(b"<Properties><Pages>12</Pages></Properties>")
        .unwrap();
    let data = read_bytes(&archive.finish().unwrap().into_inner());
    assert_eq!(data.get("title"), Some("Bilan"));
    assert_eq!(data.get("author"), Some("L. Martin"));
    assert_eq!(data.get("pages"), Some("12"));
}

#[test]
fn a_pdf_gives_its_own_title_not_a_bookmark_s() {
    let data = read_bytes(
        b"%PDF-1.4\n1 0 obj\n<</Type /Pages /Kids [] /Count 7>>\nendobj\n\
        2 0 obj\n<</Title (Chapter) /Count 99>>\nendobj\n\
        3 0 obj\n<</Title (R\\351sum\\351 \\(1\\)) /Author <FEFF00C9>>>\nendobj\n\
        trailer\n<</Root 4 0 R /Info 3 0 R>>\n",
    );
    assert_eq!(data.get("title"), Some("R\u{e9}sum\u{e9} (1)"));
    assert_eq!(data.get("author"), Some("\u{c9}"));
    assert_eq!(data.get("pages"), Some("7"));
}

#[test]
fn damaged_files_end_without_fields() {
    assert!(!read_bytes(b"").known);
    assert!(!read_bytes(b"plain text").known);
    let endless = [
        atom(b"ftyp", b"isom\0\0\0\0"),
        vec![
            0, 0, 0, 1, b'm', b'o', b'o', b'v', 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        ],
    ];
    assert!(!read_bytes(&endless.concat()).known);
    assert!(read_bytes(&[0x1a, 0x45, 0xdf, 0xa3, 0xff, 0xff])
        .tags
        .is_empty());
}
