use super::launch_viewer_application;

#[test]
fn missing_application_or_item_leaves_space_to_the_viewer() {
    let root = tempfile::tempdir().unwrap();
    let application = root.path().join("viewer.exe");
    let item = root.path().join("photo.png");
    std::fs::write(&item, b"image").unwrap();
    let text = |path: &std::path::Path| crate::utils::path_text::encode(path);
    assert_eq!(
        launch_viewer_application(&text(&application), &text(&item)),
        Ok(false)
    );
    // A folder is no application.
    assert_eq!(
        launch_viewer_application(&text(root.path()), &text(&item)),
        Ok(false)
    );
    std::fs::write(&application, b"").unwrap();
    assert_eq!(
        launch_viewer_application(&text(&application), &text(&root.path().join("gone.png"))),
        Ok(false)
    );
}
