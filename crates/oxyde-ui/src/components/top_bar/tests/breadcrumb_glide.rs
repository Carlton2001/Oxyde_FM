use super::{end_moved, entered_child};

#[test]
fn only_one_level_down_glides() {
    assert!(entered_child("/home", "/home/alice"));
    assert!(!entered_child("/home", "/home/alice/Documents"));
    assert!(!entered_child("/home/alice", "/home"));
    assert!(!entered_child("/home", "/homeBackup"));
    assert!(!entered_child("", "/"));
}

#[cfg(not(target_os = "windows"))]
#[test]
fn a_backslash_is_part_of_a_linux_name() {
    assert!(entered_child("/x", "/x/a\\b"));
    assert!(!entered_child("/x/a", "/x/a\\b"));
}

#[cfg(target_os = "windows")]
#[test]
fn windows_paths_glide_one_level_down() {
    assert!(entered_child(r"C:\Users", r"C:\Users\Alice"));
    assert!(entered_child(r"C:\", r"C:\Users"));
    assert!(!entered_child(r"C:\Users", r"C:\Users\Alice\Documents"));
    assert!(!entered_child(r"C:\Users\Alice", r"C:\Users"));
    assert!(!entered_child(r"C:\Users", r"C:\UsersBackup"));
    assert!(!entered_child("", r"C:\"));
    assert!(!entered_child(r"C:\Users", r"D:\Users\Alice"));
}

#[test]
fn a_drive_named_after_the_first_frame_shows_the_end_of_the_path_again() {
    // "C:" becomes "Local Disk (C:)": the path is longer, in the same room.
    assert!(end_moved((400.0, 900.0), (400.0, 990.0), false));
    // Nothing moves on the next frames, nor for a rounding.
    assert!(!end_moved((400.0, 990.0), (400.0, 990.4), false));
    // The first frame, then a pane made narrower.
    assert!(end_moved((0.0, 0.0), (400.0, 400.0), false));
    assert!(end_moved((400.0, 990.0), (300.0, 990.0), true));
    // A folder entered makes the path longer too: its glide goes to the end.
    assert!(!end_moved((400.0, 990.0), (400.0, 1050.0), true));
}
