use super::taskbar_folders;
use oxyde_platform_api::models::QuickAccessItem;

fn items(entries: &[(&str, &str)]) -> Vec<QuickAccessItem> {
    entries
        .iter()
        .map(|(name, path)| QuickAccessItem {
            name: name.to_string(),
            path: path.to_string(),
        })
        .collect()
}

fn paths(folders: &[(String, String)]) -> Vec<&str> {
    folders.iter().map(|(_, path)| path.as_str()).collect()
}

#[test]
fn missing_favorites_are_left_out() {
    let favorites = items(&[("Work", r"C:\Work"), ("Share", r"\\server\gone")]);
    let missing = [r"\\server\gone".to_string()].into_iter().collect();
    let (favorites, _) = taskbar_folders(&favorites, &missing, &[]);
    assert_eq!(paths(&favorites), [r"C:\Work"]);
}

#[test]
fn a_pinned_folder_that_is_a_favorite_is_listed_once_among_the_favorites() {
    let favorites = items(&[("Work", r"C:\Work")]);
    let pinned = items(&[("Work", r"C:\Work"), ("Data", r"D:\Data"), ("", r"E:\")]);
    let (favorites, pinned) = taskbar_folders(&favorites, &Default::default(), &pinned);
    assert_eq!(paths(&favorites), [r"C:\Work"]);
    assert_eq!(paths(&pinned), [r"D:\Data"]);
}
