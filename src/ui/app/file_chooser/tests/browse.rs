use super::Browsed;
use crate::ui::app::file_chooser::network::NEIGHBORHOOD;

fn open(folder: &str) -> Browsed {
    Browsed {
        folder: folder.to_string(),
        selected: Vec::new(),
    }
}

#[test]
fn only_a_real_folder_open_is_chosen_without_a_selection() {
    let home = if cfg!(target_os = "windows") {
        r"C:\Users"
    } else {
        "/home"
    };
    assert!(open(home).folder_choosable());
    let search = crate::ui::app::search::search_path(home, "report");
    assert!(!open(&search).folder_choosable());
    assert!(!open("trash://").folder_choosable());
    assert!(!open("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}").folder_choosable());
    assert!(!open(NEIGHBORHOOD).folder_choosable());
}
