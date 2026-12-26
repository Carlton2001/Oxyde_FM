use super::*;

/// 2560 x 1920 in tiles, decoded on several threads: the sandbox must let them start.
const HEIC: &[u8] = include_bytes!(
    "../../../../../oxyde-preview/src/utils/image_preview_decode/tests/heif/tiles.heic"
);

#[test]
fn a_heic_photo_is_decoded_in_the_confined_worker() {
    let executable = crate::platform::built_binary::path("oxyde");
    let folder = tempfile::tempdir().unwrap();
    let photo = folder.path().join("été.heic");
    std::fs::write(&photo, HEIC).unwrap();
    for (mode, size, limits) in [
        ("image-thumbnail", (128, 96), preview_protocol::PREVIEW),
        ("image", (1024, 768), preview_protocol::PREVIEW),
        ("image-viewer", (2560, 1920), preview_protocol::VIEWER),
    ] {
        let bytes = run_in(&executable, mode, &photo).unwrap();
        let reply = preview_protocol::decode_owned_with(bytes, limits).unwrap();
        let Reply::Images { frames, .. } = reply else {
            panic!("{mode} was not decoded")
        };
        assert_eq!(frames[0].buffer().dimensions(), size, "{mode}");
    }
}
