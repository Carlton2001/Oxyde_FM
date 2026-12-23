#[test]
fn both_views_share_one_installation_and_refuse_replacement() {
    let native: &dyn crate::platform::Platform = crate::platform::platform();
    let shared = oxyde_platform_api::platform::platform();
    assert!(std::ptr::addr_eq(native, shared));
    let media = oxyde_platform_api::platform::media_platform::<
        image::RgbaImage,
        oxyde_preview_protocol::wire::Reply<image::Frame>,
    >();
    assert!(std::ptr::addr_eq(native, media));
    assert!(
        std::panic::catch_unwind(|| oxyde_platform_api::platform::install(
            oxyde_platform_api::platform::installed()
        ))
        .is_err()
    );
    assert!(std::ptr::eq(
        shared,
        oxyde_platform_api::platform::platform()
    ));
}

/// The tests of a native package install the platform alone.
#[test]
fn forgotten_thumbnail_readers_stop_instead_of_reporting_an_unreadable_file() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("note.docx");
    std::fs::write(&source, b"not a document").unwrap();
    let stopped = std::panic::catch_unwind(|| {
        crate::platform::platform().decode_preview_worker("office-text", &source)
    });
    let Err(panic) = stopped else {
        panic!("The missing readers gave an ordinary reply");
    };
    let message = panic
        .downcast_ref::<&str>()
        .copied()
        .map(str::to_owned)
        .or_else(|| panic.downcast_ref::<String>().cloned());
    assert_eq!(
        message.as_deref(),
        Some("Thumbnail readers must be installed before use")
    );
}
