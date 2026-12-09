use super::{viewer_application_name, AppConfig};

#[test]
fn applications_are_named_by_their_program_or_their_suite() {
    assert_eq!(viewer_application_name("/opt/QuickLook.exe"), "QuickLook");
    assert_eq!(
        viewer_application_name("/opt/WinUI3Apps/PowerToys.Peek.UI.exe"),
        "PowerToys Peek"
    );
}

#[test]
fn added_applications_stay_offered_and_switch_space() {
    let mut config = AppConfig::default();
    config.add_viewer_application("C:/Tools/Peek.exe".into(), &[]);
    config.add_viewer_application("C:/Tools/QuickLook.exe".into(), &[]);
    assert_eq!(
        config.added_viewer_applications(&[]),
        ["C:/Tools/Peek.exe", "C:/Tools/QuickLook.exe"]
    );
    assert!(config.is_viewer_application("C:/Tools/QuickLook.exe"));
    // Adding a listed application again chooses it without a second entry.
    config.add_viewer_application("C:/Tools/Peek.exe".into(), &[]);
    assert_eq!(config.added_viewer_applications(&[]).len(), 2);
    assert!(config.is_viewer_application("C:/Tools/Peek.exe"));
    let mut saved: AppConfig =
        serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
    assert_eq!(saved.viewer_applications, config.viewer_applications);
    saved.reset_preferences();
    assert!(saved.viewer_application.is_none());
    assert_eq!(saved.viewer_applications, config.viewer_applications);
}

#[test]
fn removing_the_chosen_application_gives_space_back_to_the_viewer() {
    let mut config = AppConfig::default();
    config.add_viewer_application("/opt/peek".into(), &[]);
    config.add_viewer_application("/opt/look".into(), &[]);
    config.remove_viewer_application("/opt/peek");
    assert!(config.is_viewer_application("/opt/look"));
    config.remove_viewer_application("/opt/look");
    assert!(config.viewer_application.is_none());
    assert!(config.added_viewer_applications(&[]).is_empty());
}

#[test]
fn installed_applications_are_chosen_without_being_added() {
    let installed = ["/opt/look".to_string()];
    let mut config = AppConfig::default();
    config.add_viewer_application("/opt/look".into(), &installed);
    assert!(config.viewer_applications.is_empty());
    assert!(config.is_viewer_application("/opt/look"));
    // Once uninstalled and gone, Space goes back to the Viewer.
    assert!(!config.follow_installed_viewer_applications(&installed, true));
    assert!(config.follow_installed_viewer_applications(&[], false));
    assert!(config.viewer_application.is_none());
}

#[test]
fn an_application_added_by_hand_and_then_found_leaves_with_its_uninstallation() {
    let mut config = AppConfig::default();
    config.add_viewer_application("/opt/look".into(), &[]);
    config.add_viewer_application("/opt/mine".into(), &[]);
    let installed = ["/opt/look".to_string()];
    assert_eq!(config.added_viewer_applications(&installed), ["/opt/mine"]);
    assert!(config.follow_installed_viewer_applications(&installed, true));
    assert_eq!(config.viewer_applications, ["/opt/mine"]);
    // An added application whose program is gone stays, to be removed by hand.
    assert!(!config.follow_installed_viewer_applications(&[], false));
    assert!(config.is_viewer_application("/opt/mine"));
}

#[cfg(windows)]
#[test]
fn windows_paths_match_whatever_their_case_and_separators() {
    let mut config = AppConfig::default();
    config.add_viewer_application("C:\\Tools\\Peek.exe".into(), &[]);
    config.add_viewer_application("c:/tools/PEEK.EXE".into(), &[]);
    assert_eq!(config.viewer_applications, ["C:\\Tools\\Peek.exe"]);
    assert!(config.is_viewer_application("C:/TOOLS/peek.exe"));
}
