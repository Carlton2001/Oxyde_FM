use super::Output;
use crate::platform::platform;
use crate::systems::path_parents::HeldParents;
use crate::systems::staging_journal::note_in;
use std::io::Write;

/// Replacing or not: the disk may still have a replacement under its temporary name when its
/// source goes, and the next start removes what a note names.
#[test]
fn the_note_of_a_moved_file_is_emptied_before_its_source_goes() {
    for replace in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let notes = root.path().join("notes");
        let destination = root.path().join("clip.mp4");
        if replace {
            std::fs::write(&destination, b"replaced").unwrap();
        }
        let parents = HeldParents::new(&destination).unwrap();
        let output = Output::new(&parents, &destination, replace).unwrap();
        assert_eq!(output.path() != destination, replace);
        let mut file = platform()
            .create_operation_output(parents.directory(), output.path())
            .unwrap();
        file.write_all(b"moved").unwrap();
        output.capture(&file).unwrap();
        *output.journal.borrow_mut() = Some(note_in(&notes, output.path(), &file));
        let mut noted = std::fs::read_dir(&notes).unwrap();
        let note = noted.next().unwrap().unwrap().path();
        assert!(noted.next().is_none());
        drop(noted);
        // Asked of the file: Windows lists an open one with an outdated length.
        let length = || std::fs::metadata(&note).unwrap().len();
        assert!(length() > 0);
        output.settle_note().unwrap();
        assert_eq!(length(), 0);
        // Left with an open handle on the note, its folder could not go.
        *output.journal.borrow_mut() = None;
    }
}
