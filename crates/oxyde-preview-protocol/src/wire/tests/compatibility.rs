use super::*;

fn reference(reply: Reply, bytes: &[u8]) {
    let mut encoded = Vec::new();
    encode(reply, &mut encoded).unwrap();
    assert_eq!(encoded, bytes);
    let mut roundtrip = Vec::new();
    encode(decode(bytes).unwrap(), &mut roundtrip).unwrap();
    assert_eq!(roundtrip, bytes);
    for end in 0..bytes.len() {
        let prefix = &bytes[..end];
        assert!(decode(prefix).is_err(), "{end}");
        assert!(reply_kind_with(prefix, PREVIEW).is_err());
        assert!(decode_owned_with(prefix.to_vec(), PREVIEW).is_err());
    }
    encoded.push(0);
    assert!(decode(&encoded).is_err());
}

#[test]
fn v1_pixels_flags_and_delays_are_little_endian() {
    let frame = Frame {
        width: 1,
        height: 1,
        pixels: vec![0, 1, 254, 255],
        delay: (51, 2),
    };
    reference(Reply::Images { frames: vec![frame], limited: true, natural_size: Some((256,32768)) },
        b"OXYP1\0\x03\0\x01\0\0\0\x80\0\0\x01\0\0\0\x01\0\0\0\x01\0\0\0\x33\0\0\0\x02\0\0\0\0\x01\xfe\xff");
}

#[test]
fn office_and_cover_replies_keep_v1_tags_and_utf8_byte_lengths() {
    reference(Reply::Text("é".into()), b"OXYP1\x03\x02\0\0\0\xc3\xa9");
    reference(Reply::Text(String::new()), b"OXYP1\x03\0\0\0\0");
    reference(
        Reply::Error {
            limit: true,
            detail: "max".into(),
        },
        b"OXYP1\x01\x03\0\0\0max",
    );
    reference(
        Reply::Error {
            limit: false,
            detail: "bad".into(),
        },
        b"OXYP1\x02\x03\0\0\0bad",
    );
    let mut encoded = Vec::new();
    encode(
        Reply::Error {
            limit: false,
            detail: "é".repeat(1001),
        },
        &mut encoded,
    )
    .unwrap();
    assert_eq!(&encoded[..10], b"OXYP1\x02\xd0\x07\0\0");
    assert_eq!(&encoded[10..], "é".repeat(1000).as_bytes());
}

#[test]
fn malformed_v1_replies_keep_their_errors() {
    for bytes in [
        &b"OXYP2\x03\0\0\0\0"[..],
        b"OXYP1\x04",
        b"OXYP1\x03\x01\0\0\0\xff",
        b"OXYP1\x01\x01\x10\0\0",
        b"OXYP1\0\x02\x01\x80\0\0",
        b"OXYP1\0\0\x01\x04\0\0",
        b"OXYP1\0\x04",
    ] {
        let err = decode(bytes).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::Other);
        assert_eq!(err.to_string(), "Invalid preview worker reply");
    }
    assert_eq!(
        decode(b"OXYP1\x03\x01").err().unwrap().kind(),
        io::ErrorKind::UnexpectedEof
    );
}

#[test]
fn owned_pixels_reuse_the_input_and_obey_the_receivers_budget() {
    let mut bytes = Vec::new();
    encode(
        Reply::Images {
            frames: vec![Frame {
                width: 2049,
                height: 1,
                pixels: vec![5; 2049 * 4],
                delay: (0, 1),
            }],
            limited: false,
            natural_size: None,
        },
        &mut bytes,
    )
    .unwrap();
    assert!(decode(&bytes).is_err());
    assert!(decode_with(
        &bytes,
        Limits {
            side: 2049,
            pixels: 2049 * 4 - 1
        }
    )
    .is_err());
    let base = bytes.as_ptr();
    let Reply::Images { frames, .. } = decode_owned_with(bytes, VIEWER).unwrap() else {
        panic!()
    };
    assert_eq!(frames[0].pixels.as_ptr(), base);
    assert_eq!(frames[0].delay, (100, 1));
    assert_eq!(frames[0].pixels, vec![5; 2049 * 4]);
}
