use super::*;

fn stack(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| path.to_string()).collect()
}

#[test]
fn the_farthest_place_leaves_a_full_history() {
    let mut places = Vec::new();
    for index in 0..=MAX_PLACES {
        remember_place(&mut places, format!("/{index}"));
    }
    assert_eq!(places.len(), MAX_PLACES);
    assert_eq!(places.first().map(String::as_str), Some("/1"));
    assert_eq!(places.last().map(String::as_str), Some("/50"));
}

#[test]
fn a_place_is_listed_once_at_its_nearest_passage() {
    let places = stack(&["/a", "/b", "/a", "/c", "/b"]);
    assert_eq!(
        distinct_places(&places, "/d", 15),
        [(1, "/b"), (2, "/c"), (3, "/a")]
    );
}

#[test]
fn the_current_place_is_not_listed() {
    let places = stack(&["/a", "/b", "/c"]);
    assert_eq!(distinct_places(&places, "/b", 15), [(1, "/c"), (3, "/a")]);
    assert!(distinct_places(&stack(&["/a"]), "/a", 15).is_empty());
}

#[test]
fn the_limit_counts_distinct_places() {
    let places = stack(&["/a", "/b", "/c", "/b", "/c"]);
    assert_eq!(distinct_places(&places, "/d", 2), [(1, "/c"), (2, "/b")]);
    assert_eq!(distinct_places(&places, "/d", 3).len(), 3);
}

#[cfg(target_os = "windows")]
#[test]
fn spellings_of_one_windows_folder_are_one_place() {
    let places = stack(&[r"C:\Users", r"c:\users\"]);
    assert_eq!(distinct_places(&places, r"D:\", 15), [(1, r"c:\users\")]);
}
