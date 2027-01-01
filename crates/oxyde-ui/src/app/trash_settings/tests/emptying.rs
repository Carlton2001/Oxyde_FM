use super::emptied_outcome;
use crate::i18n::Message;

#[test]
fn emptied_outcome_keeps_the_usage_read_after_success() {
    assert_eq!(
        emptied_outcome::<_, String>(Ok(()), Ok((0, 0))),
        (Some((0, 0)), None)
    );
}

#[test]
fn emptied_outcome_labels_a_failed_reading_apart_from_emptying() {
    assert_eq!(
        emptied_outcome::<(u64, u64), _>(Ok(()), Err("read".to_string())),
        (None, Some((Message::TrashUsageError, "read".to_string())))
    );
}

#[test]
fn emptied_outcome_reports_a_failed_emptying_before_its_reading() {
    assert_eq!(
        emptied_outcome(Err("empty".to_string()), Ok((3, 12))),
        (
            Some((3, 12)),
            Some((Message::TrashEmptyError, "empty".to_string()))
        )
    );
    assert_eq!(
        emptied_outcome::<(u64, u64), _>(Err("empty".to_string()), Err("read".to_string())),
        (None, Some((Message::TrashEmptyError, "empty".to_string())))
    );
}
