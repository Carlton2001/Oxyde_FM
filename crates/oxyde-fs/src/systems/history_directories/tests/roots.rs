//! The root of a path is the one the scan of every root found.
use super::*;

#[test]
fn roots_are_those_of_a_scan_on_generated_trees() {
    let mut seed = 0x9e37_79b9_u64;
    let mut next = |below: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % below
    };
    let (mut nested, mut outside) = (0, 0);
    for _ in 0..300 {
        let mut folder = |depth: u64| {
            let mut path = PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" });
            for _ in 0..depth {
                path.push(["a", "ab", "b", "a b"][next(4) as usize]);
            }
            path
        };
        let roots: HashMap<_, _> = (0..12)
            .map(|index| (folder(1 + index % 5), index))
            .collect();
        for depth in 0..60 {
            let path = folder(depth % 7);
            let holding = || roots.iter().filter(|(root, _)| path.starts_with(root));
            let scanned = holding().max_by_key(|(root, _)| root.components().count());
            assert_eq!(deepest(&roots, &path), scanned, "{path:?} {roots:?}");
            nested += usize::from(holding().count() > 1);
            outside += usize::from(scanned.is_none());
        }
    }
    assert!(nested > 1_000 && outside > 1_000, "{nested} {outside}");
}
