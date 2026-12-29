use super::*;
use crate::systems::file_ops::agreement::Authority;
use crate::systems::file_ops::FileOpType;

/// An administrator could change everything.
struct Everything;
impl Authority for Everything {
    fn reach(&self, _: ProtectedChange<'_>) -> bool {
        true
    }
}

fn protected(attended: bool) -> Protected {
    let mut operation = FileOperation::new(FileOpType::Delete, Vec::new(), None, None);
    operation.agreement = Arc::new(Agreement::under(Arc::new(Everything)));
    operation.questions.attend(attended);
    Protected::new(&Arc::new(Mutex::new(operation)))
}

#[test]
fn a_system_folder_is_never_taken_apart_from_inside() {
    let system = if cfg!(windows) { r"C:\Users" } else { "/usr" };
    let (system, inside) = (Path::new(system), Path::new(system).join("below/item"));
    let protected = protected(true);
    assert!(!protected.hold(0, system, &inside));
    assert!(!protected.hold(0, system.parent().unwrap(), &inside));
    // What it holds may be selected for itself.
    assert!(protected.hold(1, &inside, &inside));
    assert!(protected.hold(2, inside.parent().unwrap(), &inside));
    assert_eq!(protected.selected(), BTreeSet::from([1, 2]));
}

#[test]
fn a_system_folder_is_known_under_another_name() {
    let root = tempfile::tempdir().unwrap();
    let alias = root.path().join("alias");
    let place = if cfg!(windows) { r"C:\Windows" } else { "/usr" };
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&alias, Path::new(place)])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(place, &alias).unwrap();
    let system = alias.join(if cfg!(windows) { "System32" } else { "lib" });
    let protected = protected(true);
    assert!(!protected.hold(0, &system, &system));
    assert!(!protected.hold(0, &system, &system.join("item")));
    let free = alias.join("below");
    assert!(protected.hold(1, &free, &free));
}

#[test]
fn nothing_waits_where_nobody_answers() {
    let item = std::env::temp_dir().join("item");
    let protected = protected(false);
    assert!(!protected.hold(0, &item, &item) && !protected.holds(0));
    assert!(matches!(protected.remove(), Settled::Done(left) if left.is_empty()));
}
