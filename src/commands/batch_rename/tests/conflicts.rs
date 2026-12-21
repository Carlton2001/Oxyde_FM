use super::*;

fn check(changes: &[(&str, &str)]) -> Result<Vec<usize>, Vec<Conflict>> {
    directory_order(
        |name| name.to_ascii_lowercase(),
        ["A", "B", "C"].map(OsStr::new),
        changes,
    )
}

#[test]
fn chains_free_names_before_reuse() {
    assert_eq!(
        check(&[("A", "b"), ("B", "C"), ("C", "D")]),
        Ok(vec![2, 1, 0])
    );
    assert_eq!(check(&[("A", "A"), ("B", "D")]), Ok(vec![1]));
}

#[test]
fn excluded_and_unchanged_files_still_occupy_names() {
    assert_eq!(check(&[("A", "B")]), Err(vec![Conflict::Occupied(0)]));
    assert_eq!(
        check(&[("A", "B"), ("B", "B")]),
        Err(vec![Conflict::Occupied(0)])
    );
    assert_eq!(
        check(&[("A", "d"), ("C", "D")]),
        Err(vec![Conflict::DuplicateTarget(0, 1)])
    );
}

#[test]
fn cycles_and_stale_sources_are_not_scheduled() {
    assert_eq!(
        check(&[("A", "B"), ("B", "A")]),
        Err(vec![Conflict::Cycle(1), Conflict::Cycle(0)])
    );
    if cfg!(windows) {
        assert_eq!(check(&[("A", "a")]), Ok(vec![0]));
    } else {
        assert_eq!(check(&[("A", "a")]), Err(vec![Conflict::CaseOnly(0)]));
    }
    assert_eq!(check(&[("a", "D")]), Err(vec![Conflict::MissingSource(0)]));
    assert_eq!(
        check(&[("A", "D"), ("A", "E")]),
        Err(vec![Conflict::AmbiguousSource(1)])
    );
}

#[test]
fn sensitive_directory_distinguishes_case() {
    assert_eq!(
        directory_order(OsStr::to_os_string, [OsStr::new("A")], &[("A", "a")]),
        Ok(vec![0])
    );
}

#[test]
fn every_conflict_is_reported_and_followers_are_not_cycles() {
    // B keeps its name, so A, which waits for it, has nothing of its own to correct.
    assert_eq!(
        directory_order(
            OsStr::to_os_string,
            ["A", "B", "C", "D", "E"].map(OsStr::new),
            &[("A", "B"), ("B", "C"), ("D", "x"), ("E", "x")],
        ),
        Err(vec![Conflict::DuplicateTarget(2, 3), Conflict::Occupied(1)])
    );
}
