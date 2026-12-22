use super::*;

/// C: > Program Files > Blackmagic Design > DaVinci Resolve > Electron > locales.
fn tree() -> Vec<Option<usize>> {
    vec![
        None,    // 0 Disque local (C:)
        Some(0), // 1 inetpub
        Some(0), // 2 PerfLogs
        Some(0), // 3 Program Files
        Some(1), // 4 Application Verifier
        Some(1), // 5 Blackmagic Design
        Some(2), // 6 DaVinci Resolve
        Some(3), // 7 AfResources
        Some(3), // 8 Electron
        Some(4), // 9 locales
        Some(4), // 10 resources
        Some(3), // 11 Fusion
        None,    // 12 next drive
    ]
}

#[test]
fn each_ancestor_draws_a_guide_down_to_the_open_folder() {
    let guides = branch(&tree(), [9]);
    let expected = HashMap::from([
        (4, 0..1),
        (5, 0..1),
        (6, 0..2),
        (7, 0..3),
        (8, 0..3),
        (9, 0..4),
    ]);
    assert_eq!(guides, expected);
}

#[test]
fn a_top_level_folder_has_no_guide() {
    assert!(branch(&tree(), [3]).is_empty());
    assert!(branch(&tree(), [0, 12]).is_empty());
}

#[test]
fn a_branch_stops_at_the_row_that_is_not_a_folder() {
    // The drive row above ends the branch, whose folders start at depth 1.
    let depths = [Some(0), None, Some(1), Some(2)];
    assert_eq!(branch(&depths, [3]), HashMap::from([(3, 1..2)]));
}

#[test]
fn every_folder_is_crossed_by_the_guides_of_its_ancestors() {
    // A drive's folders start at depth 1.
    let depths = [
        None,
        Some(1),
        Some(2),
        Some(3),
        Some(2),
        Some(1),
        None,
        Some(1),
    ];
    assert_eq!(
        levels(&depths),
        [0..0, 1..1, 1..2, 1..3, 1..2, 1..1, 0..0, 1..1]
    );
}
