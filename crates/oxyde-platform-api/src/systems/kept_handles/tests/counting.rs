use super::*;

/// The counters belong to the process: one test covers them, so that none disturbs another.
#[test]
fn kept_handles_share_one_ceiling_and_give_back_what_they_took() {
    let first = HandleRoom::counted();
    first.set_aside(CEILING - 2).unwrap();
    assert_eq!(open(), 0, "set aside is not open");
    let kept: Vec<_> = (0..3).map(|_| first.keep().unwrap()).collect();
    assert_eq!(open(), 3);

    // Another operation has what is left, whatever the first one has opened.
    let second = HandleRoom::counted();
    let error = second.set_aside(3).unwrap_err();
    let failure = ArchiveLimitFailure::from_message(&error.to_string()).unwrap();
    assert_eq!(failure.kind, ArchiveLimitKind::OpenFiles);
    assert_eq!(failure.limit, CEILING as u64);
    let last = [second.keep().unwrap(), second.keep().unwrap()];
    assert!(second.keep().is_err());
    assert_eq!(open(), 5, "a refusal opens nothing");

    // A deletion counts its own past a full ceiling, and takes nothing of it.
    let deletion = HandleRoom::counted();
    let guards = [deletion.keep_unbounded(), deletion.keep_unbounded()];
    assert_eq!(open(), 7);
    drop((guards, deletion));
    assert!(second.keep().is_err());

    // So does a plain copy, whatever it keeps.
    let copy = HandleRoom::unbounded();
    copy.set_aside(usize::MAX).unwrap();
    let folders: Vec<_> = (0..3).map(|_| copy.keep().unwrap()).collect();
    assert_eq!(open(), 8);
    assert!(second.keep().is_err());
    drop((folders, copy));
    assert_eq!(open(), 5);

    // A part takes from what its operation set aside first.
    let part = first.share(4).unwrap();
    let held = part.keep().unwrap();
    assert!(second.share(1).is_err());
    drop((part, held));

    // Uncounted, nothing is refused.
    let plain = HandleRoom::default();
    plain.set_aside(usize::MAX).unwrap();
    let file = KeptFile::new(tempfile::tempfile().unwrap(), plain.keep().unwrap());
    assert_eq!(open(), 5);
    drop((plain.keep_unbounded(), file, plain));
    assert_eq!(open(), 5);

    // A handle outlives the room it came from.
    drop(first);
    assert_eq!(open(), 5);
    second.set_aside(CEILING - 5).unwrap();
    assert!(second.set_aside(1).is_err());
    assert!(second.set_aside(usize::MAX).is_err());
    drop((kept, last, second));
    assert_eq!(open(), 0);
    let all = HandleRoom::counted();
    all.set_aside(CEILING).unwrap();
    drop(all);

    // Only ever lowered.
    lower_ceiling(10);
    lower_ceiling(CEILING);
    let room = HandleRoom::counted();
    assert!(room.set_aside(11).is_err());
    room.set_aside(10).unwrap();
}
