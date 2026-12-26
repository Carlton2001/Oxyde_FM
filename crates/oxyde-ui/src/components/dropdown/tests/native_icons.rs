use super::native_menu_icon;

#[test]
fn a_windows_entry_never_takes_the_icon_of_another_command_of_oxyde() {
    let icon = |verb: Option<&str>, label: &str| native_menu_icon(verb, label).unwrap().svg_path();
    assert_eq!(icon(Some("Edit"), "Modifier"), "icons/square-pen.svg");
    assert_eq!(icon(Some("{A}"), "Open with Zed"), "icons/app-window.svg");
    let studio = icon(Some("AnyCode"), "Ouvrir avec Visual Studio");
    assert_eq!(studio, "icons/app-window.svg");
    let git = icon(Some("git_shell"), "Open Git Bash here");
    assert_eq!(git, "icons/git-branch.svg");
    let location = icon(Some("opencontaining"), "Ouvrir l'emplacement du fichier");
    assert_eq!(location, "icons/folder-search.svg");
    assert_eq!(icon(Some("open"), "Ouvrir"), "icons/folder-open.svg");
}
