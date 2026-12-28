use super::*;

/// Names differing only by case reach one file on vfat, exFAT or a casefold folder:
/// `OXYDE_TEST_CASELESS=<mount>[:<mount>…]`.
#[test]
fn names_differing_by_case_are_told_apart_where_the_destination_ignores_case() {
    let Some(mounts) = std::env::var_os("OXYDE_TEST_CASELESS") else {
        return;
    };
    for mount in std::env::split_paths(&mounts) {
        let sources = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir_in(&mount).unwrap();
        let upper = sources.path().join("Report.txt");
        std::fs::create_dir(sources.path().join("b")).unwrap();
        let lower = sources.path().join("b/report.txt");
        std::fs::write(&upper, b"upper").unwrap();
        std::fs::write(&lower, b"lower").unwrap();
        let op = operation();
        FileOperationManager::perform_copy(
            &op,
            vec![upper.clone(), lower.clone()],
            Some(target.path().to_path_buf()),
            false,
            None,
        )
        .unwrap();
        for (name, content) in [("Report.txt", "upper"), ("report (2).txt", "lower")] {
            let arrived = std::fs::read_to_string(target.path().join(name)).unwrap();
            assert_eq!(arrived, content, "{}", mount.display());
        }
    }
}
