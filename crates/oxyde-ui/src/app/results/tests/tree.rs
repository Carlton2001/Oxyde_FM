use super::*;

#[test]
fn leaving_a_folder_out_covers_those_it_holds() {
    let mut tree = FolderTree::default();
    let ignored = |tree: &FolderTree| tree.ignored().iter().cloned().collect::<Vec<_>>();
    tree.toggle_ignored("target/debug");
    tree.toggle_ignored("doc");
    tree.toggle_ignored("target");
    assert_eq!(ignored(&tree), ["doc", "target"]);
    // It only comes back with the one it was left out with.
    tree.toggle_ignored("target/debug");
    assert_eq!(ignored(&tree), ["doc", "target"]);
    tree.toggle_ignored("target");
    assert_eq!(ignored(&tree), ["doc"]);
}
