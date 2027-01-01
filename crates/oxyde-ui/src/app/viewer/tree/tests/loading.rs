use super::*;
use crate::app::headless_tests::with_app_until;

fn names(viewer: &Viewer) -> Vec<String> {
    let Content::Tree(tree) = &viewer.content else {
        return Vec::new();
    };
    match tree.levels.get(&tree.root) {
        Some(Level::Ready(folder)) => folder
            .shown()
            .iter()
            .map(|entry| entry.name.clone())
            .collect(),
        _ => Vec::new(),
    }
}

#[::core::prelude::v1::test]
fn a_sort_changed_while_an_archive_is_indexed_reaches_its_tree() {
    with_app_until(|_, cx| {
        let owner = cx.entity();
        let viewer = cx.new(|cx| {
            let mut viewer = Viewer::blank(
                &owner,
                "viewer".into(),
                (true, true, true),
                Default::default(),
                cx,
            );
            let asked = (SortColumn::Name, SortDirection::Ascending);
            // The pane's order changed during the read.
            let now = (SortColumn::Name, SortDirection::Descending);
            viewer.source.listing.sort = now;
            let mut tree = Tree::new("a.zip".into(), viewer.source.listing);
            tree.listing.sort = now;
            viewer.replace_content(Content::Tree(tree), cx);
            let entries = ["a", "b"]
                .map(|name| FileEntry {
                    name: name.into(),
                    path: name.into(),
                    ..Default::default()
                })
                .into();
            let indexed = Indexed {
                levels: [("a.zip".to_string(), Folder::new(entries, true, asked))].into(),
                info: ArchiveInfo {
                    extracted: 0,
                    packed: None,
                    password: false,
                },
                totals: Default::default(),
            };
            viewer.publish_index(viewer.generation, asked, Ok(indexed), cx);
            viewer
        });
        let cx = cx.to_async();
        async move {
            for _ in 0..200 {
                if viewer.read_with(&cx, |viewer, _| names(viewer)) == ["b", "a"] {
                    return;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(10))
                    .await;
            }
            panic!("the tree kept the order the archive was read in");
        }
    });
}
