use super::*;

fn drive(path: &str, kind: &str, media: Option<&str>) -> DriveInfo {
    DriveInfo {
        path: path.into(),
        label: String::new(),
        drive_type: kind.into(),
        total_bytes: 0,
        free_bytes: 0,
        media_type: media.map(Into::into),
        physical_id: None,
        remote_path: None,
        file_system: None,
        volume_bytes: 0,
        volume_id: None,
        device: None,
        disk_model: None,
        locked: false,
    }
}

#[cfg(target_os = "windows")]
fn drives() -> Vec<DriveInfo> {
    vec![
        drive("C:\\", "fixed", Some("SSD")),
        drive("D:\\", "fixed", Some("SSD")),
        drive("E:\\", "fixed", Some("HDD")),
        drive("F:\\", "removable", Some("USB")),
        drive("G:\\", "fixed", Some("USB-SSD")),
        drive("Z:\\", "remote", Some("NAS")),
    ]
}

#[cfg(target_os = "windows")]
const CHEAP: [&str; 2] = ["C:\\Users\\me", "D:\\Projects"];
#[cfg(target_os = "windows")]
const COSTLY: [&str; 4] = ["E:\\Films", "F:\\Photos", "G:\\Backup", "Z:\\Team"];

#[cfg(target_os = "linux")]
fn drives() -> Vec<DriveInfo> {
    vec![
        drive("/", "fixed", Some("SSD")),
        drive("/run/media/me/Data", "fixed", None),
        drive("/run/media/me/Disk", "fixed", Some("HDD")),
        drive("/run/media/me/Key", "removable", Some("USB")),
        drive("/run/media/me/Case", "fixed", Some("USB-SSD")),
        drive("/mnt/team", "remote", None),
    ]
}

#[cfg(target_os = "linux")]
const CHEAP: [&str; 2] = ["/home/me", "/run/media/me/Data/Projects"];
#[cfg(target_os = "linux")]
const COSTLY: [&str; 4] = [
    "/run/media/me/Disk/Films",
    "/run/media/me/Key/Photos",
    "/run/media/me/Case/Backup",
    "/mnt/team/Shared",
];

/// A tab in the first of `places`, where the button is pressed, taken through the others:
/// whether the button is on in the last one.
fn follow(places: &[&str]) -> bool {
    let mut tab = tab(places[0]);
    for path in &places[1..] {
        go(&mut tab, path);
    }
    tab.show_size_histogram
}

fn tab(path: &str) -> TabState {
    let mut tab = TabState::new("tab".into(), path.into());
    tab.show_size_histogram = true;
    tab
}

fn go(tab: &mut TabState, path: &str) {
    follow_sizes(tab, path, &drives());
    tab.path = path.into();
}

fn search(root: &str) -> String {
    crate::app::search::search_path(root, "photo")
}

#[::core::prelude::v1::test]
fn the_sizes_follow_everywhere_on_internal_ssds() {
    for path in CHEAP {
        for left in CHEAP.iter().chain(&COSTLY) {
            assert!(follow(&[left, path]), "{left} to {path}");
            assert!(follow(&[left, "trash://", path]), "{left} to {path}");
            assert!(follow(&[left, &search(left), path]), "{left} to {path}");
        }
        let mut off = tab(path);
        off.reset_folder_sizes();
        go(&mut off, CHEAP[0]);
        assert!(!off.show_size_histogram);
    }
}

#[::core::prelude::v1::test]
fn a_server_a_removable_drive_or_a_hard_disk_is_never_measured_unasked() {
    for path in COSTLY {
        let inside = crate::paths::child_path(path, "deeper");
        for left in CHEAP.iter().chain(&COSTLY).filter(|left| **left != path) {
            assert!(!follow(&[left, path]), "{left} to {path}");
            // Neither deeper, nor through a place that measures nothing.
            assert!(!follow(&[left, path, &inside]), "{left} to {path}");
            assert!(!follow(&[left, path, &search(path), path]), "{path}");
            assert!(!follow(&[left, "trash://", path]), "{left} to {path}");
            // The button only waits for the way back.
            assert!(follow(&[left, path, &inside, CHEAP[0]]), "{path}");
        }
        // Pressed there, it stays on inside, back up and out of a search too.
        assert!(follow(&[path, &inside, path]), "{path}");
        assert!(follow(&[path, &search(path), &inside]), "{path}");
    }
}

#[::core::prelude::v1::test]
fn turned_off_while_it_waits_the_button_stays_off() {
    let mut tab = tab(CHEAP[0]);
    go(&mut tab, COSTLY[0]);
    assert!(tab.sizes_paused);
    tab.reset_folder_sizes();
    go(&mut tab, CHEAP[0]);
    assert!(!tab.show_size_histogram && !tab.sizes_paused);
}

/// A share opened by its address has no drive.
#[cfg(target_os = "windows")]
#[::core::prelude::v1::test]
fn a_share_without_a_letter_is_followed_only_up_and_down() {
    let (share, year) = ("\\\\nas\\team", "\\\\nas\\team\\2026");
    assert!(!follow(&["C:\\Users", share]));
    assert!(follow(&[share, year]) && follow(&[year, share]));
    assert!(!follow(&[share, "\\\\other\\team"]));
}

#[::core::prelude::v1::test]
fn crossing_the_recycle_bin_leaves_the_button_on_where_it_was_pressed() {
    for path in COSTLY {
        assert!(follow(&[path, "trash://", path]), "{path}");
        assert!(
            follow(&[path, "trash://", "__network_vincinity__", path]),
            "{path}"
        );
        assert!(!follow(&[path, "trash://", CHEAP[0], path]), "{path}");
    }
}
