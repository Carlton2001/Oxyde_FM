//! The items of the Recycle Bin an Undo looks at.
use super::*;

fn listed(path: &Path, name: &str) -> trash::TrashItem {
    trash::TrashItem {
        id: format!("$R{name}").into(),
        name: name.into(),
        original_parent: path.to_owned(),
        time_deleted: 0,
    }
}

#[test]
fn an_undo_reads_only_the_records_of_the_folders_it_restores_to() {
    let (here, there) = (Path::new(r"C:\Here"), Path::new(r"C:\There"));
    let items = [listed(here, "a"), listed(here, "b"), listed(there, "a")];
    // The Shell may hide an extension, which the record tells.
    let read = std::cell::Cell::new(0);
    let restore_name = |item: &trash::TrashItem| {
        read.set(read.get() + 1);
        let mut item = item.clone();
        item.name.push(".txt");
        item
    };
    let entry = |path: &str| HistoryDeletedItem::new(path.into(), None);
    let found = candidates(&items, &[entry(r"c:/here/A.txt")], &restore_name);
    assert_eq!((found.len(), read.take()), (2, 2));
    assert_eq!(found[0].original_path(), here.join("a.txt"));
    // An item the listing places elsewhere is looked for everywhere.
    let found = candidates(&items, &[entry(r"C:\Here\c.txt")], &restore_name);
    assert_eq!((found.len(), read.take()), (3, 3));
}
