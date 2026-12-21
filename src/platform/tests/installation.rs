#[test]
fn both_views_share_one_installation_and_refuse_replacement() {
    let native: &dyn super::Platform = super::platform();
    let shared = oxyde_platform_api::platform::platform();
    assert!(std::ptr::addr_eq(native, shared));
    assert!(
        std::panic::catch_unwind(|| oxyde_platform_api::platform::install(super::installed()))
            .is_err()
    );
    assert!(std::ptr::eq(
        shared,
        oxyde_platform_api::platform::platform()
    ));
}
