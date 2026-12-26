use super::{handle, handles, place, ALL};

#[test]
fn only_the_identifiers_of_mtp_objects_have_a_handle() {
    assert_eq!(handle("o7F"), Some(0x7f));
    assert_eq!(handle("oFFFFFFFE"), Some(0xffff_fffe));
    for other in ["s10001", "DEVICE", "o", "o1FFFFFFFF", ""] {
        assert_eq!(handle(other), None, "{other}");
    }
}

#[test]
fn the_root_of_a_storage_is_told_from_its_folders() {
    assert_eq!(place("s10001"), Some((0x10001, ALL)));
    assert_eq!(place("o7F"), Some((ALL, 0x7f)));
    assert_eq!(place("DEVICE"), None);
}

#[test]
fn an_answer_cut_short_gives_no_handles() {
    let answer =
        |numbers: &[u32]| -> Vec<u8> { numbers.iter().flat_map(|one| one.to_le_bytes()).collect() };
    assert_eq!(handles(&answer(&[0])), Some([].into()));
    assert_eq!(handles(&answer(&[2, 5, 9])), Some([5, 9].into()));
    assert_eq!(handles(&answer(&[3, 5, 9])), None);
    assert_eq!(handles(&[]), None);
}
