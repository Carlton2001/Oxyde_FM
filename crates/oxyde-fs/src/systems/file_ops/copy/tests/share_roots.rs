use super::*;

// Copying into the root of a share: Windows names it `\\?\UNC\server\share`
// without a separator, and every planned child fell outside it.
#[test]
fn files_planned_at_a_share_root_stay_inside_it() {
    let share = Path::new(r"\\localhost\C$");
    if std::fs::metadata(share).is_err() {
        return;
    }
    let tree = crate::systems::destination_tree::DestinationTree::new(share).unwrap();
    let root = tree.path().to_path_buf();
    assert!(root.join("planned.txt").starts_with(&root));
    let mut places = Destinations::new(&root, &|_| false).unwrap();
    let folder = root.join("planned folder");
    let items = [(folder.join("inner.txt"), false), (folder, true)];
    for (place, is_directory) in items.into_iter().chain([(root.join("planned.txt"), false)]) {
        assert!(places.take(&place, is_directory, &mut || Ok(())).unwrap());
    }
}
