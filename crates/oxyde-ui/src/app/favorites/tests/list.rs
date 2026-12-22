use super::{changed, eligible, item};

fn strings(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| path.to_string()).collect()
}

#[test]
fn additions_go_last_once_and_removals_keep_the_order() {
    let favorites = strings(&["/a", "/b"]);
    assert_eq!(
        changed(&favorites, &strings(&["/c", "/a", "/c"]), false),
        strings(&["/a", "/b", "/c"])
    );
    assert_eq!(
        changed(&favorites, &strings(&["/a", "/gone"]), true),
        strings(&["/b"])
    );
}

#[test]
fn a_favorite_takes_its_folder_name_and_a_root_its_path() {
    assert_eq!(item("/home/user/Projets").name, "Projets");
    assert_eq!(item("/").name, "/");
    #[cfg(windows)]
    assert_eq!(item("C:\\").name, "C:\\");
}

#[test]
fn only_folders_reached_by_their_path_qualify() {
    assert!(eligible(
        if cfg!(windows) { "C:\\Users" } else { "/home" },
        false
    ));
    assert!(!eligible("trash://", false));
    assert!(!eligible("__network_vincinity__", false));
    assert!(!eligible(
        if cfg!(windows) {
            "C:\\a.zip\\dir"
        } else {
            "/a.zip/dir"
        },
        true
    ));
}
