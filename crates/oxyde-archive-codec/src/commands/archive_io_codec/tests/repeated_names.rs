use super::*;

/// The places of the members sent, or None when all are refused.
fn sent(members: &[(&str, Option<&str>)]) -> Option<Vec<usize>> {
    let members = members.iter().map(|(name, target)| {
        let mut entry = empty_entry(9, (*name).into(), false, 0);
        entry.special = target.map(|_| Special::HardLink);
        (entry, target.map(|target| target.as_bytes().to_vec()))
    });
    let entries = last_of_each(members).ok()?;
    let ids = entries.iter().flatten().map(|entry| entry.id);
    assert!(ids.eq(0..entries.iter().flatten().count() as u64));
    let places = entries.iter().enumerate();
    Some(
        places
            .filter_map(|(at, entry)| entry.as_ref().map(|_| at))
            .collect(),
    )
}

#[test]
fn the_last_member_of_each_name_is_sent_and_a_link_never_gives_another_content() {
    assert_eq!(sent(&[("a", None), ("b", None)]), Some(vec![0, 1]));
    assert_eq!(
        sent(&[("d/a", None), ("b", None), ("./d/a", None)]),
        Some(vec![1, 2])
    );
    // Two files, on a system or another.
    assert_eq!(sent(&[("a", None), ("A", None)]), Some(vec![0, 1]));
    // A file with several names, archived twice.
    assert_eq!(sent(&[("a", None), ("a", Some("a"))]), Some(vec![0]));
    assert_eq!(
        sent(&[("a", None), ("b", Some("a")), ("a", None), ("b", Some("a"))]),
        Some(vec![2, 3])
    );
    // `b` shares the first `a`, which is not sent.
    assert_eq!(sent(&[("a", None), ("b", Some("a")), ("a", None)]), None);
}
