use super::super::result_tests::{entry, tab};
use super::*;
use oxyde_platform_api::models::DuplicateMember;
use oxyde_search::commands::duplicates::{add_missed, DuplicateSearchOptions};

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
    let asked = results.to_compare(1);
    results.compared(1, &asked, compared, Vec::new());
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
    let asked = results.to_compare(0);
    let mut compared = asked.clone();
    let gone = compared.split_off(2);
    for file in &mut compared {
        file.member.content = DuplicateContent::Identical;
    }
    results.compared(0, &asked, compared, gone);
    let now = results.found().unwrap().clone();
    assert_eq!(now.len(), 2);
    results.know(now.clone());
    assert_eq!(results.missed.len(), 1);

    let mut all = now.to_vec();
    add_missed(&mut all, results.missed.clone(), true);
    results.know(Arc::new(all));
    assert_eq!(results.to_compare(0).len(), 3);
    assert!(results.missed.is_empty());
}

#[test]
fn a_file_a_comparison_did_not_read_is_kept_aside() {
    let mut tab = tab(
        vec![entry("a/x", 0), entry("b/x", 0), entry("c/x", 0)],
        DuplicateSearchOptions::default(),
    );
    let results = tab.duplicates.as_mut().unwrap();
    // The last one came back once the two others were being read.
    let mut asked = results.to_compare(0);
    asked.truncate(2);
    // Another case of its name makes no other file on Windows.
    asked[1].path = "b/X".into();
    results.compared(0, &asked, asked.clone(), Vec::new());
    let missed: Vec<&str> = results.missed.iter().map(|file| &*file.path).collect();
    match cfg!(windows) {
        true => assert_eq!(missed, ["c/x"]),
        false => assert_eq!(missed, ["b/x", "c/x"]),
    }
}
