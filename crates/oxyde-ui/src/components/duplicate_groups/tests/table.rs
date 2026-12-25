use super::*;
use crate::scale::set_reference;

#[::core::prelude::v1::test]
fn a_narrow_table_keeps_its_columns_and_overflows() {
    set_reference(16);
    let widths = GroupWidths {
        copies: 80.0,
        file_type: 80.0,
        size: 100.0,
        modified: 140.0,
    };
    let columns = |viewport| Columns::new(viewport, widths);
    // The name and the folder share the room left, and fill the pane.
    let wide = columns(1200.0);
    assert!(wide.folder > 160.0 && wide.name > wide.folder);
    assert!((wide.content_width() - 1200.0).abs() < 0.01);
    // Under their minimum, every column stays and the table scrolls sideways.
    let narrow = columns(400.0);
    assert_eq!((narrow.name, narrow.folder), (180.0, 160.0));
    assert_eq!(narrow, columns(100.0));
    assert!(narrow.content_width() > 400.0);
}
