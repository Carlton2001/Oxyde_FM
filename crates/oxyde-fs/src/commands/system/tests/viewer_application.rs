use super::{application_exists, launch_viewer_application, typed_application};

#[test]
fn a_typed_application_must_name_a_file_and_may_be_quoted() {
    let root = tempfile::tempdir().unwrap();
    let application = root.path().join("viewer.exe");
    let text = |path: &std::path::Path| crate::utils::path_text::encode(path);
    assert_eq!(typed_application(&text(&application)), None);
    std::fs::write(&application, b"").unwrap();
    let expected = Some(text(&application));
    assert_eq!(typed_application(&text(&application)), expected);
    assert_eq!(
        typed_application(&format!("  \"{}\" ", application.display())),
        expected
    );
    assert_eq!(typed_application(&text(root.path())), None);
    assert_eq!(typed_application("   "), None);
}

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

#[test]
fn a_chosen_application_exists_as_it_was_saved() {
    let root = tempfile::tempdir().unwrap();
    let application = root.path().join("viewer.exe");
    let saved = crate::utils::path_text::encode(&application);
    assert!(!application_exists(&saved));
    std::fs::write(&application, b"").unwrap();
    assert!(application_exists(&saved));
    assert!(!application_exists(&crate::utils::path_text::encode(
        root.path()
    )));
}
