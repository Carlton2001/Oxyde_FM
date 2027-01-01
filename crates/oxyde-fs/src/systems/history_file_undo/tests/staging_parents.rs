//! The staging folder of an output is the one the scan of every removed folder found.
use super::*;

/// The rule as it was: climbs while any removed folder holds the parent.
fn scanned<'a>(path: &'a Path, remove_dirs: &[PathBuf]) -> Option<&'a Path> {
    let mut parent = path.parent()?;
    while remove_dirs.iter().any(|folder| parent.starts_with(folder)) {
        parent = parent.parent()?;
    }
    Some(parent)
}

#[test]
fn staging_folders_are_those_of_a_scan_on_generated_trees() {
    let mut seed = 0x9e37_79b9_u64;
    let mut next = |below: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % below
    };
    let root = if cfg!(windows) { "C:\\" } else { "/" };
    let (mut climbed, mut refused) = (0, 0);
    for tree in 0..300 {
        // Few names, some the beginning of another one: many folders lie below each other.
        let mut folder = |depth: u64| {
            let mut path = PathBuf::from(root);
            for _ in 0..depth {
                path.push(["a", "ab", "b", "a b"][next(4) as usize]);
            }
            path
        };
        let mut removed: Vec<_> = (0..12).map(|index| folder(1 + index % 5)).collect();
        if tree % 50 == 0 {
            removed.push(PathBuf::from(root));
        }
        let set: HashSet<&Path> = removed.iter().map(PathBuf::as_path).collect();
        for depth in 0..60 {
            let output = folder(depth % 7).join("output");
            let expected = scanned(&output, &removed);
            let found = staging_parent(&output, &set).ok();
            assert_eq!(found, expected, "{output:?} {removed:?}");
            climbed += usize::from(found.is_some_and(|found| Some(found) != output.parent()));
            refused += usize::from(found.is_none());
        }
    }
    assert!(climbed > 1_000 && refused > 100, "{climbed} {refused}");
    assert!(staging_parent(Path::new(root), &HashSet::new()).is_err());
}
