use super::*;
use crate::scale::set_reference;

#[::core::prelude::v1::test]
fn a_narrow_table_leaves_out_the_folder_then_the_date() {
    set_reference(16);
    let widths = GroupWidths {
        copies: 80.0,
        size: 100.0,
        modified: 140.0,
    };
    let columns = |viewport| Columns::new(viewport, widths);
    let wide = columns(1200.0);
    assert!(wide.folder >= 160.0 && wide.name > wide.folder);
    assert!(wide.total() <= 1200.0 - crate::style::details_horizontal_padding() + 0.01);
    let medium = columns(600.0);
    assert_eq!((medium.folder, medium.modified), (0.0, 140.0));
    let narrow = columns(400.0);
    assert_eq!((narrow.folder, narrow.modified), (0.0, 0.0));
    // Whatever the width, a name keeps some room.
    assert_eq!(columns(100.0).name, 80.0);
}
