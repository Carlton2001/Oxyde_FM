use super::*;
use futures::FutureExt;

#[::core::prelude::v1::test]
fn a_task_is_woken_only_when_the_presence_changes() {
    let presence = Presence::new();
    let mut changes = presence.follow();
    assert!(changes.seen());

    presence.set(true);
    assert!(changes.changed().now_or_never().is_none());

    presence.set(false);
    assert!(changes.changed().now_or_never().is_some());
    assert!(!changes.seen());
    assert!(changes.changed().now_or_never().is_none());
}

#[::core::prelude::v1::test]
fn each_task_learns_of_a_change_made_while_it_was_reading() {
    let presence = Presence::new();
    let (mut drives, mut quick_access) = (presence.follow(), presence.follow());
    assert!(drives.seen() && quick_access.seen());

    presence.set(false);
    presence.set(true);
    for changes in [&mut drives, &mut quick_access] {
        assert!(changes.changed().now_or_never().is_some());
        assert!(changes.seen());
    }
}

#[::core::prelude::v1::test]
fn a_task_keeps_waiting_once_oxyde_ends() {
    let presence = Presence::new();
    let mut changes = presence.follow();
    drop(presence);
    assert!(changes.changed().now_or_never().is_none());
}
