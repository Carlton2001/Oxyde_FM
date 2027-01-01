//! Items whose name Win32 reads without its final dot or space.
use crate::commands::io::rename_item_controlled_with_identity;
use crate::systems::item_rename::rename_captured_with_checkpoint;
use crate::utils::path_security::literal;
use std::{fs, path::Path};

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn renaming_an_item_leaves_its_twin_alone() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    for (name, twin) in [
        ("notes.", true),
        ("notes.", false),
        ("notes ", true),
        ("notes ", false),
    ] {
        let root = tempfile::tempdir().unwrap();
        let (listed, renamed) = (root.path().join(name), root.path().join("renamed"));
        fs::write(literal(&listed), b"chosen").unwrap();
        if twin {
            fs::write(root.path().join("notes"), b"neighbour").unwrap();
        }
        let proof = runtime
            .block_on(rename_item_controlled_with_identity(
                listed.to_string_lossy().into_owned(),
                renamed.to_string_lossy().into_owned(),
                "normal".into(),
                Default::default(),
            ))
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(&renamed).unwrap(), b"chosen");
        let neighbour = || {
            if twin {
                let kept = fs::read(root.path().join("notes")).unwrap();
                assert_eq!(kept, b"neighbour");
            }
        };
        neighbour();
        // Undo gives the name back as it was.
        rename_captured_with_checkpoint(&renamed, &listed, Some(proof), &mut || Ok(())).unwrap();
        assert_eq!(fs::read(literal(&listed)).unwrap(), b"chosen");
        neighbour();
        let left = names(root.path());
        assert_eq!(left.len(), 1 + usize::from(twin), "{left:?}");
        assert!(left.iter().any(|left| left == name));
    }
}

#[test]
fn losing_the_final_dot_is_refused_only_where_the_twin_exists() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    for twin in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let (listed, plain) = (root.path().join("notes."), root.path().join("notes"));
        fs::write(literal(&listed), b"chosen").unwrap();
        if twin {
            fs::write(&plain, b"neighbour").unwrap();
        }
        let result = runtime.block_on(rename_item_controlled_with_identity(
            listed.to_string_lossy().into_owned(),
            plain.to_string_lossy().into_owned(),
            "normal".into(),
            Default::default(),
        ));
        assert_eq!(result.is_err(), twin);
        let expected: &[u8] = if twin { b"neighbour" } else { b"chosen" };
        assert_eq!(fs::read(&plain).unwrap(), expected);
        if twin {
            assert_eq!(fs::read(literal(&listed)).unwrap(), b"chosen");
        }
    }
}
