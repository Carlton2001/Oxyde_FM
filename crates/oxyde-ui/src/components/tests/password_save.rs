use super::*;

#[::core::prelude::v1::test]
fn keys_go_through_the_choices_and_wrap() {
    use PasswordSave::{Never, Permanently, Session};
    assert_eq!(stepped(Never, "down"), Some(Session));
    assert_eq!(stepped(Session, "space"), Some(Permanently));
    assert_eq!(stepped(Permanently, "right"), Some(Never));
    assert_eq!(stepped(Never, "up"), Some(Permanently));
    assert_eq!(stepped(Never, "enter"), None);
}
