use super::*;

#[test]
fn frames_carry_a_password_or_none_and_refuse_oversized_ones() {
    let secret = ArchiveSecret::new("pässwörd".into()).unwrap();
    let mut frame = Vec::new();
    send(&mut frame, Some(&secret)).unwrap();
    assert_eq!(receive(&mut frame.as_slice()).unwrap(), Some(secret));
    let mut empty = Vec::new();
    send(&mut empty, None).unwrap();
    assert_eq!(empty, [0, 0]);
    assert_eq!(receive(&mut empty.as_slice()).unwrap(), None);
    let mut long = ((MAX_BYTES + 1) as u16).to_le_bytes().to_vec();
    long.resize(2 + MAX_BYTES + 1, b'a');
    assert!(receive(&mut long.as_slice()).is_err());
    assert!(receive(&mut [2, 0, 0xff, 0xfe].as_slice()).is_err());
    assert!(ArchiveSecret::new(String::new()).is_none());
}

#[test]
fn debug_and_logs_never_show_the_value() {
    let secret = ArchiveSecret::new("hunter2".into()).unwrap();
    assert!(!format!("{secret:?}").contains("hunter2"));
    let json = serde_json::to_string(&secret).unwrap();
    assert_eq!(
        serde_json::from_str::<ArchiveSecret>(&json).unwrap(),
        secret
    );
    assert!(serde_json::from_str::<ArchiveSecret>("\"\"").is_err());
}
