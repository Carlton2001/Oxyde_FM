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
