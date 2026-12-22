use super::*;

#[test]
fn legacy_audio_without_format_and_current_json_are_compatible() {
    let old =
        br#"{"tags":[["TrackTitle","A"]],"cover":{"width":1,"height":1,"pixels":[0,1,254,255]}}"#;
    let current = br#"{"tags":[["TrackTitle","A"]],"cover":{"width":1,"height":1,"pixels":"AAH+/w=="},"format":{"codec":null,"bitrate":null,"sample_rate":null,"bit_depth":null,"channels":null}}"#;
    for bytes in [old.as_slice(), current.as_slice()] {
        let reply: AudioMetadata = serde_json::from_slice(bytes).unwrap();
        reply.validate().unwrap();
        assert_eq!(reply.format, AudioFormat::default());
        assert_eq!(serde_json::to_vec(&reply).unwrap(), current);
        for end in 0..bytes.len() {
            assert!(serde_json::from_slice::<AudioMetadata>(&bytes[..end]).is_err());
        }
    }
    for pixels in [r#""!!!""#, "[256]", "null"] {
        let json = format!(r#"{{"tags":[],"cover":{{"width":1,"height":1,"pixels":{pixels}}}}}"#);
        assert!(serde_json::from_str::<AudioMetadata>(&json).is_err());
    }
}

#[test]
fn tag_and_codec_budgets_distinguish_bytes_from_characters() {
    let mut reply = AudioMetadata {
        tags: vec![(String::new(), "é".repeat(4096)); 32],
        ..Default::default()
    };
    reply.format.codec = Some("é".repeat(16));
    reply.validate().unwrap();
    reply.tags.push(("x".into(), String::new()));
    assert_eq!(
        reply.validate().unwrap_err().to_string(),
        "Invalid audio metadata reply"
    );
    reply.tags = vec![("x".repeat(4097), String::new())];
    assert!(reply.validate().is_err());
    reply.tags.clear();
    reply.format.codec = Some("é".repeat(17));
    assert!(reply.validate().is_err());
}
