use super::*;

#[cfg(target_os = "windows")]
const ROOT: &str = r"C:\";
#[cfg(not(target_os = "windows"))]
const ROOT: &str = "/";

fn folder(name: &str) -> String {
    Path::new(ROOT).join(name).to_string_lossy().into_owned()
}

fn locations() -> Locations {
    let mut locations = Locations::default();
    locations.add_drive(
        ROOT.into(),
        "System".into(),
        "SSD".into(),
        "icons/hard-drive.svg",
    );
    locations
}

#[test]
fn a_drive_root_checks_the_drive_instead_of_listing_a_folder() {
    let mut locations = locations();
    locations.add_folder(ROOT.into(), LocationKind::Tab);
    assert_eq!(locations.folders().count(), 0);
    assert_eq!(locations.selected_paths(), vec![ROOT.to_string()]);
}

#[test]
fn a_folder_listed_twice_keeps_one_row_and_is_checked_again() {
    let mut locations = locations();
    let path = folder("Photos");
    locations.add_folder(path.clone(), LocationKind::Tab);
    locations.toggle(&path);
    assert!(!locations.has_selection());
    locations.add_folder(
        format!("{path}{}", std::path::MAIN_SEPARATOR),
        LocationKind::Added,
    );
    assert_eq!(locations.folders().count(), 1);
    assert_eq!(locations.selected_paths(), vec![path]);
}

#[test]
fn a_folder_takes_the_disk_of_its_drive_and_is_named_after_itself() {
    let mut locations = locations();
    locations.add_folder(folder("Photos"), LocationKind::Added);
    let added = locations.folders().next().unwrap();
    assert_eq!(added.disk, "SSD");
    assert_eq!(added.drive_icon, "icons/hard-drive.svg");
    assert_eq!(added.name(), "Photos");
}

#[test]
fn removing_drops_a_folder_and_its_check_but_keeps_drives() {
    let mut locations = locations();
    let path = folder("Photos");
    locations.add_folder(path.clone(), LocationKind::Added);
    locations.toggle(ROOT);
    locations.remove(&path);
    locations.remove(ROOT);
    assert_eq!(locations.folders().count(), 0);
    assert_eq!(locations.drives().count(), 1);
    assert_eq!(locations.selected_paths(), vec![ROOT.to_string()]);
    assert_eq!(locations.selected_drives(), 1);
}

#[test]
fn only_folders_on_disk_are_searchable() {
    assert!(searchable_folder(&folder("Photos")));
    for path in [
        "",
        "trash://",
        "viewer://",
        "search://{}",
        "__network_vincinity__",
        "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
        crate::platform::WSL_ROOT,
    ] {
        assert!(!searchable_folder(path), "{path}");
    }
}

#[test]
fn a_search_to_change_checks_its_own_locations_alone() {
    let mut locations = locations();
    let (kept, asked) = (folder("Photos"), folder("Music"));
    locations.add_folder(kept.clone(), LocationKind::Tab);
    locations.select_only(vec![asked.clone(), ROOT.into()]);
    assert!(!locations.is_selected(&kept));
    assert_eq!(locations.selected_paths(), vec![ROOT.to_string(), asked]);
    assert_eq!(locations.folders().count(), 2);
}

#[test]
fn a_folder_listed_only_is_not_checked() {
    let mut locations = locations();
    let (active, other) = (folder("Photos"), folder("Music"));
    for path in [&active, &other] {
        locations.list_folder(path.clone(), LocationKind::Tab);
    }
    assert!(!locations.has_selection());
    locations.select_only(vec![active.clone()]);
    assert_eq!(locations.selected_paths(), vec![active.clone()]);
    // Checked alone, a folder goes before those already listed.
    locations.select_only(vec![other.clone()]);
    let listed: Vec<_> = locations.folders().map(|l| l.path.clone()).collect();
    assert_eq!(listed, [other, active.clone()]);
    locations.select_only(vec![active.clone()]);
    // Listing it again leaves its check alone, and gives the row it has.
    let again = format!("{active}{}", std::path::MAIN_SEPARATOR);
    assert_eq!(locations.list_folder(again, LocationKind::Tab), active);
    assert_eq!(locations.selected_paths(), vec![active]);
    assert_eq!(locations.folders().count(), 2);
}
