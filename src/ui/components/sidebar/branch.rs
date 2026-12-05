//! The guides of the sidebar's tree: one under each unfolded folder, down its
//! subfolders, those of the open folder's branch drawn stronger. The file chooser's
//! tree draws them too.
use std::collections::HashMap;
use std::ops::Range;

#[cfg(test)]
#[path = "branch/tests/guides.rs"]
mod guides_tests;

/// The depths of the guides crossing each row: one per folder above it in its tree.
/// `depths` holds each row's folder depth, `None` for a row that is not a folder.
pub(crate) fn levels(depths: &[Option<usize>]) -> Vec<Range<usize>> {
    // A drive's or Linux's folders start below it, at the tree's own top level.
    let mut top = None;
    depths
        .iter()
        .map(|depth| match depth {
            Some(depth) => (*top.get_or_insert(*depth)).min(*depth)..*depth,
            None => {
                top = None;
                0..0
            }
        })
        .collect()
}

/// The depths of the open folder's branch guides crossing each row, by row index:
/// one per ancestor folder, from the row below it down to the open folder. `depths` holds each row's
/// folder depth, `None` for a row that is not a folder; `selected` the open folder's
/// rows (one folder may show under a drive and under a favorite).
pub(crate) fn branch(
    depths: &[Option<usize>],
    selected: impl IntoIterator<Item = usize>,
) -> HashMap<usize, Range<usize>> {
    let mut guides = HashMap::new();
    for open in selected {
        let Some(Some(open_depth)) = depths.get(open).copied() else {
            continue;
        };
        // The nearest shallower folder above each row is its parent.
        let mut ancestors = Vec::new();
        let mut depth = open_depth;
        for row in (0..open).rev() {
            match depths[row] {
                Some(above) if above < depth => {
                    ancestors.push(row);
                    depth = above;
                    if depth == 0 {
                        break;
                    }
                }
                Some(_) => {}
                None => break,
            }
        }
        // Shallowest first: a row below the k first ancestors crosses their k guides.
        ancestors.reverse();
        for (index, start) in ancestors.iter().enumerate() {
            let end = ancestors.get(index + 1).copied().unwrap_or(open);
            for row in start + 1..=end {
                guides.insert(row, depth..depth + index + 1);
            }
        }
    }
    guides
}
