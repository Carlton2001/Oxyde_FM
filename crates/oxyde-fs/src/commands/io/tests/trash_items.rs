use super::*;

/// The listing is given, so that nothing asks for the real Recycle Bin.
#[test]
fn several_items_of_the_bin_take_their_origin_from_one_listing() {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("$Recycle.Bin").join("user");
    fs::create_dir_all(&bin).unwrap();
    let mut listed = std::collections::HashMap::new();
    let mut contents = Vec::new();
    for name in ["a.txt", "b.txt"] {
        let content = bin.join(format!("$R{name}"));
        fs::write(&content, name).unwrap();
        let item = trash::TrashItem {
            id: content.clone().into_os_string(),
            name: name.into(),
            original_parent: r"C:\Before".into(),
            time_deleted: 12,
        };
        let place = crate::commands::ops::normalize_restore_path(&content);
        listed.insert(place, item);
        contents.push(content);
    }
    contents.push(bin.join("$Rnever listed.txt"));
    fs::write(&contents[2], "other").unwrap();
    let mut trash = TrashItems {
        listed: Some(listed),
    };
    let origins = contents.iter().map(|content| {
        let path = content.to_string_lossy().into_owned();
        let found = get_file_properties_with(path, &mut trash).unwrap();
        (found.original_path, found.deleted_time)
    });
    let of = |path: &str| (Some(path.to_owned()), Some(12_000));
    assert_eq!(
        origins.collect::<Vec<_>>(),
        [of(r"C:\Before\a.txt"), of(r"C:\Before\b.txt"), (None, None)]
    );
}
