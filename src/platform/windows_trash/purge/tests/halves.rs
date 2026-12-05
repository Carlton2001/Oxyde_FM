use super::*;
use std::cell::Cell;
use std::path::Path;

/// A Shell deletion: it goes in order and stops at the first item named `locked`.
fn shell(calls: &Cell<usize>) -> impl Fn(&[PathBuf]) -> Result<(), String> + '_ {
    move |batch| {
        calls.set(calls.get() + 1);
        for path in batch {
            if path.file_name().is_some_and(|name| name == "locked") {
                return Err("in use".into());
            }
            std::fs::remove_file(path).unwrap();
        }
        Ok(())
    }
}

fn files(root: &Path, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| {
            let path = root.join(name);
            std::fs::create_dir_all(&path).unwrap();
            let file = path.join(if name.starts_with("locked") {
                "locked"
            } else {
                "free"
            });
            std::fs::write(&file, b"x").unwrap();
            file
        })
        .collect()
}

#[test]
fn an_item_that_refuses_holds_back_only_itself() {
    let root = tempfile::tempdir().unwrap();
    let names: Vec<String> = (0..64).map(|index| format!("item{index}")).collect();
    let mut names: Vec<&str> = names.iter().map(String::as_str).collect();
    names.insert(0, "locked-first");
    names.insert(40, "locked-middle");
    let paths = files(root.path(), &names);
    let calls = Cell::new(0);

    let error = what_can_go(paths.clone(), &shell(&calls)).unwrap_err();
    assert!(
        error.contains("locked-first") && error.ends_with("in use"),
        "{error}"
    );
    let left: Vec<_> = paths.iter().filter(|path| path.exists()).collect();
    assert_eq!(left, [&paths[0], &paths[40]]);
    // By halves: a few batches per refusing item, not one call per item.
    assert!(calls.get() < 30, "{}", calls.get());
}

#[test]
fn a_batch_that_goes_is_one_call() {
    let root = tempfile::tempdir().unwrap();
    let paths = files(root.path(), &["a", "b", "c"]);
    let calls = Cell::new(0);
    what_can_go(paths.clone(), &shell(&calls)).unwrap();
    assert_eq!(calls.get(), 1);
    assert!(paths.iter().all(|path| !path.exists()));
    assert!(what_can_go(Vec::new(), &shell(&calls)).is_ok());
    assert_eq!(calls.get(), 1);
}

#[test]
fn a_record_goes_with_its_content_and_stays_with_content_left() {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("$Recycle.Bin").join("S-1-5-21-1");
    std::fs::create_dir_all(&bin).unwrap();
    let mut ids = Vec::new();
    for (code, content) in [("A1.txt", "free"), ("B2.txt", "locked")] {
        std::fs::create_dir(bin.join(format!("$R{code}"))).unwrap();
        std::fs::write(bin.join(format!("$R{code}")).join(content), b"x").unwrap();
        std::fs::write(bin.join(format!("$I{code}")), b"record").unwrap();
        ids.push(bin.join(format!("$R{code}")));
    }
    // A folder goes as one item: the fake Shell removes it unless it holds `locked`.
    let delete = |batch: &[PathBuf]| -> Result<(), String> {
        for path in batch {
            if path.join("locked").exists() {
                return Err("in use".into());
            }
            std::fs::remove_dir_all(path).unwrap();
        }
        Ok(())
    };
    items(ids, &delete).unwrap_err();
    assert!(!bin.join("$RA1.txt").exists() && !bin.join("$IA1.txt").exists());
    assert!(bin.join("$RB2.txt").exists() && bin.join("$IB2.txt").exists());
}
