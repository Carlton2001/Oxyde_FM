use super::*;
use std::io::Write;

fn matrix([a, b, c, d]: [i32; 4]) -> Matrix {
    let numbers = [a * ONE, b * ONE, 0, c * ONE, d * ONE, 0];
    let bytes: Vec<u8> = numbers
        .iter()
        .flat_map(|number| number.to_be_bytes())
        .collect();
    bytes.try_into().unwrap()
}

#[test]
fn only_the_turn_is_left_of_a_mirrored_video() {
    let left = |given| mirrored(matrix(given));
    // An iPhone's front camera, held upright: a quarter turn, then mirrored.
    assert_eq!(left([0, 1, 1, 0]), Some(matrix([0, 1, -1, 0])));
    assert_eq!(left([0, -1, -1, 0]), Some(matrix([0, -1, 1, 0])));
    assert_eq!(left([-1, 0, 0, 1]), Some(matrix([1, 0, 0, 1])));
    assert_eq!(left([1, 0, 0, -1]), Some(matrix([-1, 0, 0, -1])));
    // Media Foundation shows these as they ask.
    for turn in [[1, 0, 0, 1], [0, 1, -1, 0], [-1, 0, 0, -1], [0, -1, 1, 0]] {
        assert_eq!(left(turn), None, "{turn:?}");
    }
    for strange in [[2, 0, 0, -1], [1, 1, 1, 0], [0, 0, 0, 0]] {
        assert_eq!(left(strange), None, "{strange:?}");
    }
}

fn part(kind: &[u8; 4], inside: &[u8]) -> Vec<u8> {
    let length = (inside.len() + 8) as u32;
    [&length.to_be_bytes(), &kind[..], inside].concat()
}

fn track(kind: &[u8; 4], version: u8, shown: Matrix) -> Vec<u8> {
    let mut header = vec![0; if version == 1 { 52 } else { 40 }];
    header[0] = version;
    header.extend(shown);
    header.extend([0; 20]);
    let handler = [&[0; 8], &kind[..], &[0; 12]].concat();
    let media = part(b"mdia", &part(b"hdlr", &handler));
    part(b"trak", &[part(b"tkhd", &header), media].concat())
}

/// The index comes last, as in the files of a phone, and the pictures after the sound.
fn film(version: u8, shown: Matrix) -> Vec<u8> {
    let tracks = [
        track(b"soun", version, matrix([1, 0, 0, 1])),
        track(b"vide", version, shown),
    ];
    [
        part(b"ftyp", b"qt  "),
        part(b"mdat", &[7; 3000]),
        part(b"moov", &tracks.concat()),
    ]
    .concat()
}

fn written(bytes: &[u8]) -> File {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    file.rewind().unwrap();
    file
}

#[test]
fn the_file_is_read_with_the_turn_in_place_of_the_mirror() {
    let (asked, turn) = (matrix([0, 1, 1, 0]), matrix([0, 1, -1, 0]));
    for version in [0, 1] {
        let expected = film(version, turn);
        let file = written(&film(version, asked));
        let (at, found) = turn_alone(&file).unwrap().unwrap();
        assert_eq!(found, turn);
        let source: IStream = Turned {
            file: Mutex::new((file, 0)),
            size: expected.len() as u64,
            at,
            turn,
        }
        .into();
        // Whatever the pieces it is read by.
        for piece in [7, 16, 1000, 10_000] {
            unsafe { source.Seek(0, STREAM_SEEK_SET, None) }.unwrap();
            let mut read = Vec::new();
            loop {
                let (mut bytes, mut length) = (vec![1; piece], 0);
                let place = bytes.as_mut_ptr().cast();
                unsafe { source.Read(place, piece as u32, Some(&mut length)) }
                    .ok()
                    .unwrap();
                read.extend_from_slice(&bytes[..length as usize]);
                if (length as usize) < piece {
                    break;
                }
            }
            assert!(read == expected, "version {version}, pieces of {piece}");
        }
        let mut now = 0;
        unsafe { source.Seek(-5, STREAM_SEEK_END, Some(&mut now)) }.unwrap();
        assert_eq!(now, expected.len() as u64 - 5);
    }
}

#[test]
fn other_files_are_left_to_the_system() {
    let plain = film(0, matrix([0, 1, -1, 0]));
    assert!(turn_alone(&written(&plain)).unwrap().is_none());
    // Cut short, or no video at all.
    let mirrored = film(0, matrix([0, 1, 1, 0]));
    let cut = &mirrored[..mirrored.len() - 100];
    assert!(turn_alone(&written(cut)).unwrap().is_none());
    assert!(turn_alone(&written(&[0; 64])).unwrap().is_none());
    assert!(turn_alone(&written(b"RIFF")).is_err());
}
