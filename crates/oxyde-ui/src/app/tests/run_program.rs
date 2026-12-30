use super::{
    may_be_program, place_row, replace_row, runs_directly, shown_command, sorted_together,
};
use crate::components::dropdown::DropdownItem;
use crate::platform::{Program, ProgramKind, ProgramStamp, ProgramTerminal, RunBlock};
use oxyde_platform_api::models::FileEntry;
use std::ffi::OsString;

fn program(kind: ProgramKind) -> Program {
    Program {
        kind,
        terminal: ProgramTerminal::Offered,
        launch: None,
        needs_permission: false,
        blocked: None,
        stamp: ProgramStamp {
            device: 1,
            inode: 1,
            size: 1,
            modified: (0, 0),
            changed: (0, 0),
        },
    }
}

#[test]
fn run_as_a_program_asks_only_where_something_is_to_be_decided() {
    assert_eq!(runs_directly(&program(ProgramKind::Script)), Some(true));
    assert_eq!(runs_directly(&program(ProgramKind::Binary)), Some(false));
    assert_eq!(runs_directly(&program(ProgramKind::AppImage)), Some(false));
    // Its name can lie: the command is shown first.
    assert_eq!(runs_directly(&program(ProgramKind::DesktopEntry)), None);
    let mut unmarked = program(ProgramKind::Script);
    unmarked.needs_permission = true;
    assert_eq!(runs_directly(&unmarked), None);
    let mut blocked = program(ProgramKind::Binary);
    blocked.blocked = Some(RunBlock::NoExecVolume);
    assert_eq!(runs_directly(&blocked), None);
}

#[test]
fn items_opened_together_are_never_run() {
    let paths = ["a.txt", "b.sh", "c.AppImage", "d.desktop", "tool"]
        .map(String::from)
        .to_vec();
    let programs = vec![
        None,
        Some(program(ProgramKind::Script)),
        Some(program(ProgramKind::AppImage)),
        Some(program(ProgramKind::DesktopEntry)),
        Some(program(ProgramKind::Binary)),
    ];
    let together = sorted_together(paths, programs);
    assert_eq!(together.open, ["a.txt"]);
    let shown: Vec<_> = together.show.iter().map(|(path, _)| path).collect();
    assert_eq!(shown, ["b.sh", "d.desktop"]);
    assert_eq!(together.left_out, 2);
}

#[test]
fn the_command_shown_keeps_each_argument_apart() {
    let shown = |arguments: &[&str]| {
        shown_command(&arguments.iter().map(OsString::from).collect::<Vec<_>>())
    };
    assert_eq!(shown(&["sh", "-c", "touch /x"]), "sh -c 'touch /x'");
    assert_eq!(shown(&["/opt/run", "it's", ""]), "/opt/run 'it'\\''s' ''");
    // What would hide a part of it, or show it in another order, is made visible.
    let disguised = "a\u{61c}\u{200b}\u{200d}\u{2028}\u{2029}\u{202e}\u{2060}\u{feff}\nb";
    assert_eq!(shown(&[disguised]), format!("'a{}b'", "\u{fffd}".repeat(9)));
    // Letters or signs that draw nothing.
    let blank = "a\u{ad}\u{34f}\u{115f}\u{1160}\u{180e}\u{2061}\u{2064}\u{2800}\u{3164}\u{ffa0}b";
    assert!(shown(&[blank]).contains(&format!("a{}b", "\u{fffd}".repeat(10))));
    let plain = "\u{e9}t\u{e9}-\u{d55c}\u{ae00}-\u{1112}\u{1161}-\u{4e2d}";
    assert_eq!(shown(&[plain]), plain);
}

#[test]
fn the_menu_row_is_offered_from_what_the_listing_already_knows() {
    let file = |path: &str, mode: u32| FileEntry {
        path: path.into(),
        mode: Some(mode),
        ..Default::default()
    };
    for offered in [
        file("/a/run.sh", 0o644),
        file("/a/App.AppImage", 0o644),
        file("/a/a.desktop", 0o644),
        file("/a/tool", 0o755),
    ] {
        assert!(may_be_program(&offered), "{}", offered.path);
    }
    // FAT, NTFS or SMB volumes give every file the permission.
    for left in [
        file("/a/photo.jpg", 0o777),
        file("/a/notes.txt", 0o755),
        file("/a/film.mkv", 0o755),
        file("/a/README", 0o644),
    ] {
        assert!(!may_be_program(&left), "{}", left.path);
    }
}

#[test]
fn the_menu_row_is_enabled_where_it_is() {
    let row = |label: &str| DropdownItem::new(label, |_, _| {});
    let mut items = vec![row("Open"), row("Open with")];
    let mut waiting = row("Run");
    waiting.is_dimmed = true;
    assert!(place_row(&mut items, "Open", waiting));
    let labels = |items: &[DropdownItem]| {
        items
            .iter()
            .map(|item| (item.label.clone(), item.is_dimmed))
            .collect::<Vec<_>>()
    };
    let expected = |dimmed| {
        vec![
            ("Open".to_owned(), false),
            ("Run".to_owned(), dimmed),
            ("Open with".to_owned(), false),
        ]
    };
    assert_eq!(labels(&items), expected(true));
    replace_row(&mut items, "Run", row("Run"));
    assert_eq!(labels(&items), expected(false));
    assert!(!place_row(&mut items, "Absent", row("Run")));
}
