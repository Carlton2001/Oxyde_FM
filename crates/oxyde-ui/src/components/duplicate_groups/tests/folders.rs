use super::*;

#[::core::prelude::v1::test]
fn a_folder_tells_whether_its_copies_count() {
    let ignored = BTreeSet::from(["target/debug".to_owned(), "doc".to_owned()]);
    for (folder, standing) in [
        ("target", Standing::Partial),
        ("target/debug", Standing::Ignored),
        ("target/debug/build", Standing::IgnoredAbove),
        ("target/release", Standing::Kept),
        ("docs", Standing::Kept),
    ] {
        assert_eq!(Standing::of(folder, &ignored), standing, "{folder}");
    }
}
