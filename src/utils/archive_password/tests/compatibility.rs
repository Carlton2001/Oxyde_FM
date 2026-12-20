use super::*;

#[test]
fn listing_secret_has_a_little_endian_byte_length_and_requires_the_entire_body() {
    for value in [String::new(), "é".repeat(512)] {
        let secret = ArchiveSecret::new(value.clone());
        let mut bytes = Zeroizing::new(Vec::new());
        send(&mut *bytes, secret.as_ref()).unwrap();
        assert_eq!(bytes[..2], if value.is_empty() { [0, 0] } else { [0, 4] });
        assert!(&bytes[2..] == value.as_bytes());
        for end in 0..bytes.len() {
            assert_eq!(
                read_frame(&mut &bytes[..end]).unwrap_err().kind(),
                io::ErrorKind::UnexpectedEof
            );
        }
        assert_eq!(read_frame(&mut bytes.as_slice()).unwrap(), secret);
    }
    assert!(ArchiveSecret::new("é".repeat(513)).is_none());
}
