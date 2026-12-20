use super::*;

fn unexpected() -> io::Error {
    io::Error::other("unexpected")
}

#[test]
fn search_distinguishes_limit_parse_and_framing_errors() {
    for (kind, tag, expected) in [
        (io::ErrorKind::FileTooLarge, 1, io::ErrorKind::FileTooLarge),
        (io::ErrorKind::TimedOut, 2, io::ErrorKind::InvalidData),
        (io::ErrorKind::InvalidData, 2, io::ErrorKind::InvalidData),
    ] {
        let mut bytes = Vec::new();
        wire::encode(search::reply(Err(io::Error::new(kind, "bad"))), &mut bytes).unwrap();
        assert_eq!(
            bytes,
            [b"OXYP1".as_slice(), &[tag], b"\x03\0\0\0bad"].concat()
        );
        let err = search::decode(&bytes, unexpected).unwrap_err();
        assert_eq!(err.kind(), expected);
        assert_eq!(err.to_string(), "bad");
        assert!(matches!(decode_preview(&bytes),Err(CommandError::Other(detail)) if detail=="bad"));
    }
    let err = search::decode(b"OXYP1\x03\x02", unexpected).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
}

#[test]
fn search_never_returns_a_truncated_preview_or_accepts_a_viewer_budget() {
    assert_eq!(search::MAX_SOURCE, 128 * 1024 * 1024);
    assert_eq!(search::MAX_REPLY, 8 * 1024 * 1024 + 4096);
    let mut bytes = Vec::new();
    wire::encode(search::reply(Ok("é".repeat(4 * 1024 * 1024))), &mut bytes).unwrap();
    assert_eq!(
        search::decode(&bytes, unexpected).unwrap().len(),
        8 * 1024 * 1024
    );
    bytes.clear();
    wire::encode(reply(Ok("x".repeat(8 * 1024 * 1024 + 1))), &mut bytes).unwrap();
    assert_eq!(decode_document(&bytes).unwrap().len(), 8 * 1024 * 1024 + 1);
    assert_eq!(
        search::decode(&bytes, unexpected).unwrap_err().to_string(),
        "unexpected"
    );
}
