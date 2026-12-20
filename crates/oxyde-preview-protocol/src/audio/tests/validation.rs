use super::*;

#[test]
fn rejects_invalid_cover_pixels_and_excessive_tags() {
    let mut metadata = AudioMetadata {
        tags: vec![],
        cover: Some(Cover {
            width: 513,
            height: 1,
            pixels: vec![0; 2052],
        }),
        ..Default::default()
    };
    assert!(metadata.validate().is_err());
    metadata.cover = Some(Cover {
        width: 1,
        height: 1,
        pixels: vec![0; 3],
    });
    assert!(metadata.validate().is_err());
    metadata.cover = None;
    metadata.tags = vec![("key".into(), "value".into()); MAX_TAGS + 1];
    assert!(metadata.validate().is_err());
}

#[test]
fn cover_pixels_travel_as_base64_and_arrays_still_read() {
    let cover = Cover {
        width: 1,
        height: 1,
        pixels: vec![0, 1, 254, 255],
    };
    let text = serde_json::to_string(&cover).unwrap();
    assert!(text.contains("\"pixels\":\"AAH+/w==\""), "{text}");
    let read: Cover = serde_json::from_str(&text.replace("\"AAH+/w==\"", "[0,1,254,255]")).unwrap();
    assert_eq!(read.pixels, cover.pixels);
}
