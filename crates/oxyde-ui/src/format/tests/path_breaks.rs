use super::*;

/// The lines a text could be cut into, by the marks alone.
fn pieces(text: &str) -> Vec<String> {
    let text = breakable_paths(text.to_owned());
    text.split(BREAK)
        .map(|piece| piece.replace(JOINED, ""))
        .collect()
}

#[test]
fn paths_break_after_their_separators_once_the_first_folder_is_there() {
    assert_eq!(
        pieces(r"From: C:\Users\Someone\a folder"),
        [r"From: C:\Users\", r"Someone\", "a folder"]
    );
    assert_eq!(
        pieces(r"\\server\share\folder"),
        [r"\\server\", r"share\", "folder"]
    );
    assert_eq!(pieces(r"D:\"), [r"D:\"]);
    assert!(breakable_paths(r"C:\Users").contains(JOINED));
    for unchanged in ["/home/someone/a", "no path: here"] {
        assert_eq!(breakable_paths(unchanged).as_ref(), unchanged);
    }
}
