use super::*;

const SIDE: u32 = 1024;

#[test]
fn fit_keeps_both_sides_bounded_for_extreme_ratios() {
    for (width, height, expected) in [
        (72.0, 144.0, (512, 1024)),
        (144.0, 72.0, (1024, 512)),
        (72.0, 720.0, (102, 1024)),
        (720.0, 72.0, (1024, 102)),
        (f32::MIN_POSITIVE, f32::MAX, (1, 1024)),
        (f32::MAX, f32::MIN_POSITIVE, (1024, 1)),
        (f32::from_bits(1), f32::from_bits(1), (1024, 1024)),
    ] {
        let layout = PixelLayout::fit_within(width, height, SIDE).unwrap();
        assert_eq!((layout.width, layout.height), expected);
        assert!(layout.byte_len <= 4 * 1024 * 1024);
    }
}

#[test]
fn fit_rejects_nonfinite_and_nonpositive_page_sizes() {
    for invalid in [0.0, -0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(PixelLayout::fit_within(invalid, 72.0, SIDE).is_err());
        assert!(PixelLayout::fit_within(72.0, invalid, SIDE).is_err());
    }
}

#[test]
fn layout_checks_both_boundaries_before_allocating() {
    assert_eq!(
        PixelLayout::bounded(1024, 1024, SIDE).unwrap().byte_len,
        4 * 1024 * 1024
    );
    for (width, height) in [
        (0, 1),
        (1, 0),
        (SIDE + 1, 1),
        (1, SIDE + 1),
        (u32::MAX, u32::MAX),
    ] {
        assert!(PixelLayout::bounded(width, height, SIDE).is_err());
    }
}

#[test]
fn pages_past_the_size_budget_are_listed_unmeasured() {
    let mut measured = Vec::new();
    let sizes = list_sizes(3, std::time::Duration::ZERO, |index| {
        measured.push(index);
        Ok((600.0, 800.0))
    })
    .unwrap();
    assert_eq!(measured, [0]);
    assert_eq!(sizes, "600 800\n0 0\n0 0\n");
    assert_eq!(
        crate::platform::thumbnails::parse_pdf_sizes(&sizes).unwrap(),
        [(600.0, 800.0); 3]
    );
    assert!(list_sizes(0, SIZE_BUDGET, |_| unreachable!()).is_err());
}

#[test]
fn an_unreadable_page_keeps_its_line_and_only_unreadable_documents_are_refused() {
    let sizes = list_sizes(3, SIZE_BUDGET, |index| match index {
        1 => Err(CommandError::Other("Unreadable".into())),
        _ => Ok((600.0, 800.0)),
    });
    assert_eq!(sizes.unwrap(), "600 800\n0 0\n600 800\n");
    let unreadable = |_| Err(CommandError::Other("Unreadable".into()));
    assert!(list_sizes(3, SIZE_BUDGET, unreadable).is_err());
}
