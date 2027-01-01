use super::Boundaries;

#[test]
fn a_refused_rename_spares_the_other_files_between_the_same_volumes_only() {
    let mut boundaries = Boundaries::default();
    assert!(!boundaries.separate(1, Some(2)));
    boundaries.refused(1, Some(2));
    assert!(boundaries.separate(1, Some(2)));
    for (from, into) in [(2, Some(1)), (1, Some(3)), (1, Some(1)), (1, None)] {
        assert!(!boundaries.separate(from, into));
    }
    // Two mounts of one volume, or a folder that does not tell its own: nothing is known.
    boundaries.refused(4, Some(4));
    boundaries.refused(5, None);
    assert!(!boundaries.separate(4, Some(4)));
    assert!(!boundaries.separate(5, None));
}

#[test]
fn each_destination_folder_tells_its_own_volume() {
    let root = tempfile::tempdir().unwrap();
    let tree = crate::systems::destination_tree::DestinationTree::new(root.path()).unwrap();
    let mut boundaries = Boundaries::default();
    let volume = boundaries.volume_of(&root.path().join("a"), tree.directory());
    assert!(volume.is_some());
    assert_eq!(
        boundaries.volume_of(&root.path().join("b"), tree.directory()),
        volume
    );
    assert_eq!(boundaries.last.unwrap().0, root.path());
}
