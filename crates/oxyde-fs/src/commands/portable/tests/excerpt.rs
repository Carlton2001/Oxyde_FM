use super::*;
use std::io::Read;
use std::ops::Range;

/// What was read of `file`, and the copy made of it.
fn excerpt(wanted: Wanted, file: &[u8]) -> (Vec<Range<u64>>, Vec<u8>) {
    let mut copied = tempfile::tempfile().unwrap();
    let mut read = Vec::new();
    let mut at = |offset: u64, length: u64| {
        read.push(offset..offset + length);
        Ok(file[offset as usize..(offset + length) as usize].to_vec())
    };
    copy(wanted, file.len() as u64, &mut at, &mut copied).unwrap();
    let mut bytes = Vec::new();
    copied.rewind().unwrap();
    copied.read_to_end(&mut bytes).unwrap();
    (read, bytes)
}

fn total(read: &[Range<u64>]) -> u64 {
    read.iter().map(|range| range.end - range.start).sum()
}

/// `length` bytes unlike those of a hole.
fn sound(length: u64) -> Vec<u8> {
    (0..length).map(|index| (index % 251 + 1) as u8).collect()
}

fn part(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut bytes = (content.len() as u32 + 8).to_be_bytes().to_vec();
    bytes.extend_from_slice(kind);
    bytes.extend_from_slice(content);
    bytes
}

fn table(kind: &[u8; 4], entries: u32, numbers: &[u32]) -> Vec<u8> {
    let mut content = vec![0; 4];
    for number in std::iter::once(&entries).chain(numbers) {
        content.extend_from_slice(&number.to_be_bytes());
    }
    part(kind, &content)
}

/// A track of 1000 units a second, in chunks of ten samples `apart` bytes from each other.
fn track(handler: &[u8; 4], sample: u32, samples: u32, first: u32, apart: u32) -> Vec<u8> {
    let chunks: Vec<_> = (0..samples / 10)
        .map(|chunk| first + chunk * apart)
        .collect();
    let tables = [
        table(b"stts", 1, &[samples, sample]),
        table(b"stsc", 1, &[1, 10, 1]),
        table(b"stco", chunks.len() as u32, &chunks),
    ];
    let mut kind = vec![0; 8];
    kind.extend_from_slice(handler);
    let media = [
        table(b"mdhd", 0, &[0, 1000, 0]),
        part(b"hdlr", &kind),
        part(b"minf", &part(b"stbl", &tables.concat())),
    ];
    part(b"trak", &part(b"mdia", &media.concat()))
}

const DATA: u32 = 12 << 20;
const FIRST: u32 = 24;

/// A film of `samples` images, 25 a second, whose chunks are a mebibyte apart.
fn film(samples: u32) -> Vec<u8> {
    let tracks = [
        // Read by nobody: its only sample lasts as long as the film.
        track(b"meta", 1_000_000, 10, FIRST, 0),
        track(b"vide", 40, samples, FIRST, 1 << 20),
    ];
    let mut film = part(b"ftyp", b"isomisom");
    film.extend(part(b"mdat", &sound(DATA.into())));
    film.extend(part(b"moov", &tracks.concat()));
    film
}

#[test]
fn a_small_file_is_copied_whole() {
    let file = sound(100_000);
    let (read, copied) = excerpt(Wanted::Cover, &file);
    assert_eq!(read, std::slice::from_ref(&(0..100_000)));
    assert_eq!(copied, file);
    assert!(excerpt(Wanted::Frame, &[]).1.is_empty());
}

#[test]
fn the_tags_of_a_song_are_copied_without_its_sound() {
    const PICTURE: u32 = 900_000;
    let mut flac = b"fLaC\0\0\0\x22".to_vec();
    flac.extend(sound(0x22));
    flac.push(0x86);
    flac.extend_from_slice(&PICTURE.to_be_bytes()[1..]);
    flac.extend(sound(PICTURE.into()));

    let mut mp3 = b"ID3\x04\0\0".to_vec();
    mp3.extend([PICTURE >> 21, PICTURE >> 14, PICTURE >> 7, PICTURE].map(|bits| bits as u8 & 0x7F));
    mp3.extend(sound(PICTURE.into()));

    for tags in [flac, mp3] {
        let end = tags.len();
        let mut song = tags;
        song.extend(sound(6 << 20));
        let (read, copied) = excerpt(Wanted::Cover, &song);
        assert_eq!(copied.len(), song.len());
        assert!(copied[..end] == song[..end]);
        assert!(copied[6 << 20..].iter().all(|byte| *byte == 0));
        assert!(total(&read) < 1_000_000);
    }
}

#[test]
fn the_first_seconds_of_a_film_are_copied_with_its_table() {
    // Ten seconds of 25 images, the last at three seconds is in the eighth chunk.
    let film = film(110);
    let (read, copied) = excerpt(Wanted::Frame, &film);
    let (start, end) = (FIRST as usize, FIRST as usize + (8 << 20));
    let moov = 16 + 8 + DATA as usize;
    assert_eq!(copied.len(), film.len());
    assert!(copied[..end] == film[..end], "{read:?}");
    assert!(copied[end..moov].iter().all(|byte| *byte == 0));
    assert!(copied[moov..] == film[moov..]);
    // The cover of a song in the same format is in the table.
    let (_, copied) = excerpt(Wanted::Cover, &film);
    assert!(copied[start..moov].iter().skip(16).all(|byte| *byte == 0));
    assert!(copied[moov..] == film[moov..]);
}

#[test]
fn a_film_shorter_than_what_is_wanted_is_copied_whole() {
    let film = film(50);
    assert!(excerpt(Wanted::Frame, &film).1 == film);
}

#[test]
fn an_unknown_format_gives_its_start_and_its_end() {
    let file = sound(20 << 20);
    for wanted in [Wanted::Cover, Wanted::Frame] {
        let (read, copied) = excerpt(wanted, &file);
        assert_eq!(read, [0..16, 0..START, (18 << 20)..(20 << 20)]);
        assert!(copied[..START as usize] == file[..START as usize]);
        assert!(copied[18 << 20..] == file[18 << 20..]);
    }
}

#[test]
fn a_damaged_file_is_neither_followed_nor_read_whole() {
    let film = film(110);
    let moov = &film[24 + DATA as usize..];
    for at in 0..moov.len() {
        for byte in [0, 0xFF] {
            let mut moov = moov.to_vec();
            moov[at] = byte;
            first_seconds(&moov);
            first_seconds(&moov[..at]);
        }
    }
    let mut endless = part(b"ftyp", &[]);
    endless.resize(8 << 20, 0);
    assert!(total(&excerpt(Wanted::Frame, &endless).0) < 1000);
    let mut blocks = b"fLaC".to_vec();
    blocks.resize(8 << 20, 0);
    assert!(total(&excerpt(Wanted::Cover, &blocks).0) < MIB);
}

#[test]
fn a_device_that_gives_no_part_says_so_before_anything_is_copied() {
    let mut copied = tempfile::tempfile().unwrap();
    let mut refused = |_, _| Err(io::ErrorKind::Unsupported.into());
    let error = copy(Wanted::Cover, 10 * MIB, &mut refused, &mut copied).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert_eq!(copied.stream_position().unwrap(), 0);
}
