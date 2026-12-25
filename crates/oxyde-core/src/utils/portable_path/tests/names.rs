use super::*;

#[test]
fn a_path_names_the_device_then_its_folders() {
    let path = "mtp://Pixel 7/Espace de stockage interne partagé/DCIM/";
    let segments = segments(path).unwrap();
    assert_eq!(
        segments,
        ["Pixel 7", "Espace de stockage interne partagé", "DCIM"]
    );
    assert_eq!(
        folder(&segments[0], &segments[1..]),
        path.trim_end_matches('/')
    );
    for other in ["mtp://", "mtp:", "smb://nas/share", r"C:\mtp", "", "é"] {
        assert_eq!(super::segments(other), None, "{other}");
    }
}

#[test]
fn a_separator_in_a_name_adds_no_folder() {
    let path = child(&root("HP C6180/C7180"), r"a\b");
    let segments = segments(&path).unwrap();
    assert_eq!(segments.len(), 2);
    assert!(same("HP C6180/C7180", &segments[0]) && same(r"a\b", &segments[1]));
    assert!(same("DCIM", "dcim") && !same("DCIM", "DCIM2"));
}

#[test]
fn devices_of_one_name_are_numbered() {
    assert_eq!(
        unique(["Pixel 7", "pixel 7", "Canon", "Pixel 7"].into_iter()),
        ["Pixel 7", "pixel 7 (2)", "Canon", "Pixel 7 (3)"]
    );
}

#[test]
fn a_path_splits_into_its_folder_and_name() {
    assert_eq!(
        split(r"mtp://Pixel 7/Partagé\DCIM/a.jpg"),
        Some(("mtp://Pixel 7/Partagé/DCIM".into(), "a.jpg".into()))
    );
    assert_eq!(
        split("mtp://Pixel 7/Partagé"),
        Some(("mtp://Pixel 7".into(), "Partagé".into()))
    );
    assert_eq!(split("mtp://Pixel 7"), None);
    assert_eq!(
        normalized(r"mtp://Pixel 7\Partagé\"),
        Some("mtp://Pixel 7/Partagé".into())
    );
}

#[test]
fn a_folder_holds_its_content_and_not_its_namesakes() {
    let folder = "mtp://Pixel 7/Partagé/DCIM";
    assert!(is_within("mtp://pixel 7/partagé/dcim/Camera", folder));
    assert!(is_within(folder, folder) && same_path(folder, "MTP://Pixel 7/Partagé/dcim/"));
    assert!(!is_within("mtp://Pixel 7/Partagé/DCIM2", folder));
    assert!(!is_within("mtp://Pixel 7/Partagé", folder));
    assert!(!is_within(r"C:\DCIM", folder) && !same_path(r"C:\DCIM", r"C:\DCIM"));
}
