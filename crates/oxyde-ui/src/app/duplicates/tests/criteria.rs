use super::*;

#[::core::prelude::v1::test]
fn system_and_application_folders_are_left_out_by_default() {
    let options = Criteria::saved(None).options();
    assert!(options.by_name && options.by_size && !options.by_content);
    assert!(options.skip_managed_folders && options.skip_hard_links);
}

#[::core::prelude::v1::test]
fn criteria_saved_before_that_choice_stay_readable() {
    let saved = serde_json::json!([false, true, true]);
    let options = Criteria::saved(Some(&saved)).options();
    assert!(!options.by_name && options.by_size && options.by_content);
    assert!(options.skip_managed_folders && options.skip_hard_links);
    let saved = serde_json::json!([true, true, false, false]);
    let options = Criteria::saved(Some(&saved)).options();
    assert!(!options.skip_managed_folders && options.skip_hard_links);
}

#[::core::prelude::v1::test]
fn criteria_come_back_as_saved_and_an_unreadable_value_is_ignored() {
    let criteria = Criteria([false, true, false, false, false]);
    assert_eq!(Criteria::saved(Some(&criteria.to_save())), criteria);
    assert_eq!(Criteria::from(criteria.options()), criteria);
    for wrong in [serde_json::json!([true]), serde_json::json!("x")] {
        assert_eq!(Criteria::saved(Some(&wrong)), Criteria::default());
    }
}

#[::core::prelude::v1::test]
fn leaving_folders_out_compares_nothing_by_itself() {
    assert!(!Criteria([false, false, false, true, true]).compares());
    assert!(Criteria([false, false, true, false, false]).compares());
}
