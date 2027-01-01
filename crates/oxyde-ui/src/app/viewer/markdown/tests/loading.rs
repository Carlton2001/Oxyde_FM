use super::Markdown;
use gpui::{px, ListOffset};

fn batch(count: usize) -> Vec<super::super::Block> {
    (0..count)
        .map(|index| super::super::Block {
            kind: super::super::Kind::Paragraph,
            text: index.to_string(),
            spans: Vec::new(),
            containers: std::sync::Arc::from([]),
            marker: None,
            links: Vec::new(),
            anchors: Vec::new(),
            section: None,
            continued: false,
            table_row: 0,
            tabs: Vec::new(),
        })
        .collect()
}

#[test]
fn appending_batches_keeps_the_initial_and_scrolled_anchor() {
    let mut document = Markdown::empty(false);
    document.append_batch(batch(32));
    assert_eq!(document.list.logical_scroll_top().item_ix, 0);
    document.list.scroll_to(ListOffset {
        item_ix: 12,
        offset_in_item: px(7.0),
    });
    document.append_batch(batch(32));
    let anchor = document.list.logical_scroll_top();
    assert_eq!(anchor.item_ix, 12);
    assert_eq!(anchor.offset_in_item, px(7.0));
    assert_eq!(document.blocks.borrow().len(), 64);
}

#[test]
fn an_image_on_screen_is_not_given_up_for_another() {
    let mut document = Markdown::empty(false);
    for index in 0..4 {
        let state = super::super::ImageState::Failed;
        document
            .images
            .insert(index, (format!("{index}.png"), state));
    }
    // Rows 1 to 4 are shown: 1 to 3 in the last frame, 4 in this one.
    document.painted.borrow_mut()[1].extend([1, 2, 3]);
    document.painted.borrow_mut()[0].insert(4);
    assert_eq!(document.evictable_image(4), Some(0));
    document.images.remove(&0);
    assert_eq!(document.evictable_image(4), None);
}
