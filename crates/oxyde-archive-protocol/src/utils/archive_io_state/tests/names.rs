use super::*;

fn member(id: u64, name: &str) -> Frame {
    Frame::new(Message::Entry {
        entry: Entry {
            id,
            name: name.into(),
            directory: false,
            size: 0,
            modified: None,
            created: None,
            accessed: None,
            special: None,
            mode: 0o644,
            extras: None,
        },
    })
}

#[test]
fn names_differing_only_by_case_are_one_file_only_on_windows() {
    let limits = Limits {
        entries: 4,
        bytes: 0,
        depth: 4,
        seconds: 1,
        decoded: 0,
    };
    let mut state = ExtractionState::new(limits, None, false).unwrap();
    state.accept(&member(0, "src/Makefile")).unwrap();
    assert_eq!(
        state.accept(&member(1, "src/makefile")).is_err(),
        cfg!(windows)
    );
    assert_eq!(
        name_key(std::path::Path::new("A/B")) == name_key(std::path::Path::new("a/b")),
        cfg!(windows)
    );
}

/// The parent keeps every target in memory until the end.
#[test]
fn the_targets_of_an_archive_are_bounded_together() {
    use crate::utils::archive_io_protocol::Special;
    use crate::utils::archive_links::{MAX_TARGET, MAX_TARGETS};
    let mut state = ExtractionState::new(
        Limits {
            entries: 1 << 20,
            bytes: 1 << 40,
            depth: 4,
            seconds: 1,
            decoded: 1 << 40,
        },
        None,
        false,
    )
    .unwrap();
    let allowed = (MAX_TARGETS / MAX_TARGET) as u64;
    for id in 0..=allowed {
        let entry = Entry {
            id,
            name: format!("l{id}"),
            directory: false,
            size: MAX_TARGET as u64,
            mode: 0o777,
            modified: None,
            created: None,
            accessed: None,
            special: Some(Special::SymbolicLink),
            extras: None,
        };
        let accepted = state.accept(&Frame::new(Message::Entry { entry }));
        assert_eq!(accepted.is_ok(), id < allowed, "{id}");
        if let Err(error) = accepted {
            let failure = ArchiveLimitFailure::from_message(&error.to_string()).unwrap();
            assert_eq!(failure.kind, ArchiveLimitKind::LinkTargets);
            assert_eq!(failure.limit, MAX_TARGETS as u64);
        }
    }
}
