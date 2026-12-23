use super::*;
use std::cell::RefCell;

/// Records the calls made on it; each one answers `error`, if any.
#[derive(Default)]
struct Recorder {
    calls: RefCell<Vec<&'static str>>,
    error: Option<io::ErrorKind>,
}

impl Recorder {
    fn call(&self, name: &'static str) -> io::Result<()> {
        self.calls.borrow_mut().push(name);
        self.error.map_or(Ok(()), |kind| Err(kind.into()))
    }
}

impl Output for Recorder {
    fn sync(&self) -> io::Result<()> {
        self.call("sync")
    }
    fn write_back(&self) -> io::Result<()> {
        self.call("write back")
    }
}

#[test]
fn a_kept_file_waits_for_its_device_a_view_does_not_and_names_need_neither() {
    assert_eq!(Durability::default(), Durability::Kept);
    // Linux file managers leave an extraction to the page cache.
    let kept: (&[&str], _) = if cfg!(target_os = "windows") {
        (&["sync"], Some(Stage::OutputDurable))
    } else {
        (&[], None)
    };
    for (durability, (calls, stage)) in [
        (Durability::Kept, kept),
        (
            Durability::View,
            (&["write back"], Some(Stage::OutputWrittenBack)),
        ),
        (Durability::Metadata, (&[], None)),
    ] {
        let file = Recorder::default();
        assert_eq!(durability.settle(&file).unwrap(), stage);
        assert_eq!(*file.calls.borrow(), calls, "{durability:?}");
        // A write the device refused is an error, never a file taken for settled.
        let failing = Recorder {
            error: Some(io::ErrorKind::StorageFull),
            ..Recorder::default()
        };
        assert_eq!(durability.settle(&failing).is_err(), !calls.is_empty());
    }
}

/// Windows refuses both flushes on a handle that cannot write: an answer from the system,
/// which a call left out would not give.
#[cfg(target_os = "windows")]
#[test]
fn both_flushes_reach_the_system() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("decoded");
    std::fs::write(&path, b"content").unwrap();
    let written = File::options().write(true).open(&path).unwrap();
    let read_only = File::open(&path).unwrap();
    for durability in [Durability::Kept, Durability::View] {
        durability.settle(&written).unwrap();
        let error = durability.settle(&read_only).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }
    assert_eq!(Durability::Metadata.settle(&read_only).unwrap(), None);
}
