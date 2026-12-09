use super::AppConfig;

#[test]
fn viewer_defaults_and_saved_choices_round_trip() {
    let legacy: AppConfig = serde_json::from_str("{}").unwrap();
    assert!(legacy.viewer_markdown_rendered);
    assert!(legacy.viewer_syntax_highlighting);
    assert!(legacy.viewer_media_autoplay);
    assert_eq!(legacy.media_volume, 100);
    assert!(legacy.viewer_application.is_none());
    let config = AppConfig {
        viewer_markdown_rendered: false,
        viewer_syntax_highlighting: false,
        viewer_media_autoplay: false,
        media_volume: 35,
        viewer_application: Some("C:/Tools/Viewer.exe".into()),
        ..AppConfig::default()
    };
    let saved: AppConfig = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
    assert!(!saved.viewer_markdown_rendered);
    assert!(!saved.viewer_syntax_highlighting);
    assert!(!saved.viewer_media_autoplay);
    assert_eq!(saved.media_volume, 35);
    assert_eq!(
        saved.viewer_application.as_deref(),
        Some("C:/Tools/Viewer.exe")
    );
}
