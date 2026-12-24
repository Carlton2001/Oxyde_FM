use super::{opaque, HEADER};

#[test]
fn rows_are_flipped_padded_and_laid_on_white() {
    // Red, transparent black, then a half-transparent blue and an opaque green.
    let bgra = [
        0, 0, 255, 255, 0, 0, 0, 0, //
        255, 0, 0, 128, 0, 255, 0, 255,
    ];
    let dib = opaque(2, 2, &bgra).unwrap();
    assert_eq!(dib.len(), HEADER + 16);
    assert_eq!(dib[14..16], 24_u16.to_le_bytes());
    assert_eq!(dib[HEADER..HEADER + 8], [255, 127, 127, 0, 255, 0, 0, 0]);
    assert_eq!(dib[HEADER + 8..], [0, 0, 255, 255, 255, 255, 0, 0]);
}

#[test]
fn pixels_that_do_not_fill_the_image_are_refused() {
    assert!(opaque(2, 2, &[0; 12]).is_err());
    assert!(opaque(0, 0, &[]).is_err());
}
