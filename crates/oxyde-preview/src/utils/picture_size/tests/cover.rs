use super::*;
use std::io::Cursor;

fn picture(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(width, height)
        .write_to(&mut bytes, image::ImageFormat::Jpeg)
        .unwrap();
    bytes.into_inner()
}

fn cover(bytes: &[u8]) -> Option<Cover> {
    read(&mut Cursor::new(bytes))
}

fn joined(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// A tag of `version` holding these frames, then padding and some sound.
fn id3(version: u8, frames: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let number = |value: usize| -> [u8; 4] {
        let value = value as u32;
        if version == 3 {
            value.to_be_bytes()
        } else {
            [21, 14, 7, 0].map(|shift| (value >> shift) as u8 & 0x7f)
        }
    };
    let mut body = Vec::new();
    for (name, content) in frames {
        body.extend(name.as_bytes());
        if version == 2 {
            body.extend(&(content.len() as u32).to_be_bytes()[1..]);
        } else {
            body.extend(number(content.len()));
            body.extend([0, 0]);
        }
        body.extend(content);
    }
    body.extend([0; 200]);
    let size = [21, 14, 7, 0].map(|shift| (body.len() >> shift) as u8 & 0x7f);
    joined(&[b"ID3", &[version, 0, 0], &size, &body, b"\xff\xfb\x90\0"])
}

#[test]
fn an_mp3_gives_the_shape_of_its_front_cover() {
    let (back, front) = (picture(300, 200), picture(400, 400));
    let latin = |kind: u8, bytes: &[u8]| joined(&[b"\0image/jpeg\0", &[kind], b"text\0", bytes]);
    // UTF-16: its zero bytes end nothing by themselves.
    let wide = |kind: u8, bytes: &[u8]| {
        joined(&[
            b"\x01image/jpeg\0",
            &[kind],
            b"\xff\xfea\0b\0\0\0".as_slice(),
            bytes,
        ])
    };
    for version in [3, 4] {
        let title = ("TIT2", b"\0Title".to_vec());
        for frames in [
            vec![title.clone(), ("APIC", latin(3, &front))],
            vec![("APIC", latin(4, &back)), ("APIC", wide(3, &front))],
        ] {
            assert_eq!(cover(&id3(version, &frames)), Some(Cover::Sized(400, 400)));
        }
        let only_back = id3(version, &[("APIC", latin(4, &back))]);
        assert_eq!(cover(&only_back), Some(Cover::Sized(300, 200)));
        assert_eq!(cover(&id3(version, &[title])), Some(Cover::Missing));
    }
    let old = joined(&[b"\0JPG\x03text\0", &front]);
    assert_eq!(
        cover(&id3(2, &[("PIC", old)])),
        Some(Cover::Sized(400, 400))
    );
    assert_eq!(cover(b"\xff\xfb\x90\0 sound alone"), Some(Cover::Missing));
}

#[test]
fn a_flac_gives_the_shape_of_the_picture_and_not_the_one_it_tells() {
    let block = |kind: u8, content: &[u8]| {
        joined(&[&[kind], &(content.len() as u32).to_be_bytes()[1..], content])
    };
    let held = joined(&[
        &3u32.to_be_bytes(),
        &10u32.to_be_bytes(),
        b"image/jpeg",
        &2u32.to_be_bytes(),
        b"ab",
        &[0; 20],
        &picture(320, 240),
    ]);
    let info = block(0, &[0; 34]);
    let song = joined(&[b"fLaC", &info, &block(6, &held), &block(0x81, &[0; 64])]);
    assert_eq!(cover(&song), Some(Cover::Sized(320, 240)));
    let bare = joined(&[b"fLaC", &info, &block(0x81, &[0; 64])]);
    assert_eq!(cover(&bare), Some(Cover::Missing));
    // Behind a tag without a picture, with a footer or not; `id3` ends with 4 bytes of sound.
    let mut tag = id3(4, &[("TIT2", b"\0Title".to_vec())]);
    tag.truncate(tag.len() - 4);
    assert_eq!(cover(&joined(&[&tag, &song])), Some(Cover::Sized(320, 240)));
    assert_eq!(cover(&joined(&[&tag, &bare])), Some(Cover::Missing));
    assert_eq!(cover(&tag), Some(Cover::Missing));
    tag[5] = 0x10;
    let footer = [0; 10];
    assert_eq!(
        cover(&joined(&[&tag, &footer, &song])),
        Some(Cover::Sized(320, 240))
    );
}

#[test]
fn an_m4a_gives_the_shape_of_its_cover() {
    let atom = |name: &[u8], content: &[u8]| {
        joined(&[&(content.len() as u32 + 8).to_be_bytes(), name, content])
    };
    let song = |items: &[u8]| {
        let meta = joined(&[&[0; 4], &atom(b"hdlr", &[0; 25]), &atom(b"ilst", items)]);
        let moov = atom(b"udta", &atom(b"meta", &meta));
        joined(&[
            &atom(b"ftyp", b"M4A \0\0\0\0"),
            &atom(b"mdat", &[0; 5000]),
            &atom(b"moov", &moov),
        ])
    };
    let data = |content: &[u8]| atom(b"data", &joined(&[&[0; 8], content]));
    let title = atom(b"\xa9nam", &data(b"Title"));
    let covered = joined(&[&title, &atom(b"covr", &data(&picture(500, 480)))]);
    assert_eq!(cover(&song(&covered)), Some(Cover::Sized(500, 480)));
    assert_eq!(cover(&song(&title)), Some(Cover::Missing));
}

#[test]
fn the_tag_of_a_wav_or_aiff_is_found_among_its_chunks() {
    let frame = joined(&[b"\0image/jpeg\0\x03\0", &picture(256, 256)]);
    let tag = id3(3, &[("APIC", frame)]);
    for little in [true, false] {
        let chunk = |name: &[u8], content: &[u8]| {
            let size = content.len() as u32;
            let size = if little {
                size.to_le_bytes()
            } else {
                size.to_be_bytes()
            };
            let pad = vec![0; content.len() % 2];
            joined(&[name, &size, content, &pad])
        };
        let (head, name): (&[u8], &[u8]) = if little {
            (b"RIFF\0\0\0\0WAVE", b"id3 ")
        } else {
            (b"FORM\0\0\0\0AIFF", b"ID3 ")
        };
        let sound = chunk(b"data", &[0; 333]);
        let song = joined(&[head, &sound, &chunk(name, &tag)]);
        assert_eq!(cover(&song), Some(Cover::Sized(256, 256)));
        assert_eq!(cover(&joined(&[head, &sound])), Some(Cover::Missing));
    }
}

#[test]
fn what_the_tags_do_not_tell_is_left_to_the_worker() {
    let ogg = b"OggS and its first pages: ARTIST=someone, ".as_slice();
    assert_eq!(cover(ogg), Some(Cover::Missing));
    assert_eq!(cover(&joined(&[ogg, b"metadata_block_picture=AAAA"])), None);
    let mut rewritten = id3(4, &[("APIC", vec![0; 40])]);
    rewritten[5] = 0x80;
    assert_eq!(cover(&rewritten), None);
    assert_eq!(cover(b""), None);
    assert_eq!(cover(b"plain text, no sound in it"), None);
    // Cut anywhere, or with a length that leads outside.
    let frame = joined(&[b"\0image/jpeg\0\x03\0", &picture(256, 256)]);
    let mut song = id3(3, &[("APIC", frame)]);
    for end in 0..64 {
        cover(&song[..end]);
    }
    song[14] = 0xff;
    assert_eq!(cover(&song), None);
}
