use super::super::result_tests::{entry, tab};
use super::*;
use oxyde_platform_api::models::DuplicateMember;
use oxyde_search::commands::duplicates::DuplicateSearchOptions;

#[test]
fn a_comparison_replaces_what_was_known_of_its_group_alone() {
    let mut tab = tab(
        vec![
            entry("a/x", 0),
            entry("b/x", 0),
            entry("a/y", 1),
            entry("b/y", 1),
        ],
        DuplicateSearchOptions::default(),
    );
    let results = tab.duplicates.as_mut().unwrap();
    let compared: Vec<FoundFile> = results
        .to_compare(1)
        .into_iter()
        .map(|mut file| {
            file.member = DuplicateMember {
                content: DuplicateContent::Identical,
                ..file.member
            };
            file
        })
        .collect();
    assert_eq!(compared.len(), 2);
    results.compared(1, compared, Vec::new());
    // Compared once, a group has nothing left to compare; the other one still has.
    assert!(results.to_compare(1).is_empty());
    assert_eq!(results.to_compare(0).len(), 2);
    assert_eq!(results.found().unwrap().len(), 4);
}

#[test]
fn a_group_is_shown_as_compared_until_its_comparison_is_dropped() {
    let mut tab = tab(vec![entry("a/x", 0), entry("b/x", 0)], Default::default());
    assert!(tab.compared_groups().is_empty());
    let token = Arc::new(AtomicBool::new(false));
    let results = tab.duplicates.as_mut().unwrap();
    results
        .comparing
        .insert(0, Arc::new(SearchCancellation(token.clone())));
    assert_eq!(tab.compared_groups(), HashSet::from([0]));
    tab.duplicates.as_mut().unwrap().comparing.remove(&0);
    assert!(token.load(Ordering::Relaxed));
}

#[test]
fn a_file_back_after_the_comparison_of_its_group_is_known_again() {
    let mut tab = tab(
        vec![entry("a/x", 0), entry("b/x", 0), entry("c/x", 0)],
        DuplicateSearchOptions::default(),
    );
    let results = tab.duplicates.as_mut().unwrap();
    let mut compared = results.to_compare(0);
    let gone = compared.split_off(2);
    for file in &mut compared {
        file.member.content = DuplicateContent::Identical;
    }
    results.compared(0, compared, gone.clone());
    assert_eq!(results.found().unwrap().len(), 2);
    assert!(!results.bring_back(Vec::new()));
    assert!(results.bring_back(gone));
    assert_eq!(results.to_compare(0).len(), 3);
    assert!(results.missed.is_empty());
}
