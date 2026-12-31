use super::half_rest;

#[test]
fn a_centered_part_leaves_the_odd_pixel_below_it() {
    assert_eq!(half_rest(35.0, 20.0), 7.0);
    assert_eq!(half_rest(35.0, 26.0), 4.0);
    assert_eq!(half_rest(35.0, 25.0), 5.0);
    // Lengths that come back from logical pixels are not whole.
    assert_eq!(half_rest(34.999_996, 26.000_004), 4.0);
}

#[test]
fn a_part_larger_than_its_room_overflows_on_both_sides() {
    assert_eq!(half_rest(20.0, 24.0), -2.0);
    assert_eq!(half_rest(20.0, 25.0), -2.0);
}
