use super::{may_take_files, receivable, ProgramDrop};
use crate::platform::{DropOnFile, Program, ProgramKind, ProgramStamp, ProgramTerminal};
use gpui::{point, px, Pixels, Point};
use oxyde_platform_api::models::FileEntry;
use std::rc::Rc;

fn path(name: &str) -> String {
    if cfg!(windows) {
        format!("C:\\{}", name.replace('/', "\\"))
    } else {
        format!("/{name}")
    }
}

fn program() -> DropOnFile {
    DropOnFile::Program(Box::new(Program {
        kind: ProgramKind::Binary,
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
    }))
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

/// A drag of `files` over `target`, which was read as `taken`.
fn over(files: &[String], target: &str, taken: Option<DropOnFile>) -> ProgramDrop {
    let mut drop = ProgramDrop::default();
    drop.carry(&Rc::new(files.to_vec()), true);
    drop.read
        .insert(target.to_owned(), Some(taken.map(Rc::new)));
    drop.over = Some(super::Over {
        path: target.to_owned(),
        name: "tool".into(),
        position: at(50.0, 10.0),
        refused: None,
    });
    drop
}

#[test]
fn a_program_takes_real_files_only() {
    assert!(receivable(&[path("a/one.txt"), path("b/two folder")]));
    for left in [
        vec![],
        vec![path("a/one.txt"), "mtp://phone/card/photo.jpg".into()],
        vec!["trash://item".into()],
        vec![path("a/archive.zip/inside.txt")],
        vec!["relative.txt".into()],
    ] {
        assert!(!receivable(&left), "{left:?}");
    }
    // The archive itself is a file like another.
    assert!(receivable(&[path("a/archive.zip")]));
}

#[test]
fn a_file_is_never_a_target_of_itself_nor_a_plain_one_a_target() {
    let tool = path("tools/tool");
    let files = [path("a/one.txt")];
    assert!(over(&files, &tool, Some(program()))
        .program_over()
        .is_some());
    assert!(over(&files, &tool, Some(DropOnFile::Shell))
        .program_over()
        .is_some());
    assert!(over(&files, &tool, None).program_over().is_none());
    let with_itself = [path("a/one.txt"), tool.clone()];
    assert!(over(&with_itself, &tool, Some(program()))
        .takes(&tool)
        .is_none());

    // Not yet read, it is none either.
    let mut pending = over(&files, &tool, Some(program()));
    pending.read.insert(tool.clone(), None);
    assert!(pending.program_over().is_none());
}

#[test]
fn a_folder_shortcut_takes_what_no_program_can() {
    let link = path("tools/folder.lnk");
    let folder = DropOnFile::Folder(path("elsewhere"));
    let trashed = [path("a/one.txt")];
    let mut drop = over(&trashed, &link, Some(folder));
    drop.allowed = false;
    assert!(drop.takes(&link).is_some());
    assert!(drop.program_over().is_none());
    let mut drop = over(&trashed, &link, Some(program()));
    drop.allowed = false;
    assert!(drop.takes(&link).is_none());
}

#[test]
fn a_press_that_slips_onto_a_program_of_its_folder_starts_nothing() {
    let tool = path("a/tool");
    let files = [path("a/one.txt")];
    let mut drop = over(&files, &tool, Some(program()));
    drop.begin(at(50.0, 8.0), &files);
    drop.carry(&Rc::new(files.to_vec()), true);
    drop.read
        .insert(tool.clone(), Some(Some(Rc::new(program()))));
    assert!(!drop.moved_enough(&tool, at(50.0, 10.0)));
    assert!(drop.moved_enough(&tool, at(50.0, 20.0)));
    // From another folder, the pointer has travelled.
    assert!(drop.moved_enough(&path("tools/tool"), at(50.0, 8.0)));
}

#[test]
fn an_ended_drag_leaves_nothing_behind() {
    let tool = path("tools/tool");
    let mut drop = over(&[path("a/one.txt")], &tool, Some(program()));
    let before = drop.drag;
    assert!(drop.end());
    assert!(drop.takes(&tool).is_none());
    assert_eq!(drop.drag, before + 1);
    assert!(!drop.end(), "nothing left to end");
    assert_eq!(drop.drag, before + 1);
}

#[test]
fn only_files_that_may_take_others_are_read() {
    let file = |name: &str| FileEntry {
        path: path(name),
        name: name.rsplit('/').next().unwrap().into(),
        mode: Some(0o644),
        ..Default::default()
    };
    assert!(may_take_files(&file("a/tool.desktop")));
    assert_eq!(may_take_files(&file("a/notes.txt")), cfg!(windows));
    for left in [
        FileEntry {
            is_dir: true,
            ..file("a/tool.desktop")
        },
        file("a/archive.zip"),
        file("a/disk.iso"),
        FileEntry {
            is_cloud_placeholder: true,
            ..file("a/tool.desktop")
        },
        FileEntry {
            path: "mtp://phone/card/tool.desktop".into(),
            ..file("a/tool.desktop")
        },
    ] {
        assert!(!may_take_files(&left), "{}", left.path);
    }
}

#[test]
fn a_drop_on_a_program_asks_about_it_with_the_files() {
    crate::app::headless_tests::with_app(|app, cx| {
        let tool = path("tools/tool");
        let files = Rc::new(vec![path("a/one.txt"), path("a/two words.txt")]);
        let ready = |app: &mut crate::app::OxydeApp| {
            app.program_drop
                .read
                .insert(tool.clone(), Some(Some(Rc::new(program()))));
        };

        // The secondary button asks what to do with the folder: no program.
        app.drag_secondary = true;
        app.drag_moved(&files, false, false, cx);
        ready(app);
        assert!(!app.drag_over_file(&tool, "tool", at(5.0, 5.0), cx));
        assert_eq!(app.dragged_program(), None);
        app.end_program_drag();

        app.drag_secondary = false;
        app.drag_moved(&files, false, false, cx);
        ready(app);
        assert!(app.drag_over_file(&tool, "tool", at(5.0, 5.0), cx));
        assert_eq!(app.dragged_program(), Some("tool"));
        assert!(app.program_rows().is_over(&tool));
        // A move that no file answers has left the program.
        app.drag_moved(&files, false, false, cx);
        assert_eq!(app.dragged_program(), None);
        assert!(!app.drop_on_program(&tool, at(5.0, 5.0), cx));
        assert!(app.run_program.is_none());

        assert!(app.drag_over_file(&tool, "tool", at(5.0, 5.0), cx));
        assert!(app.drop_on_program(&tool, at(5.0, 5.0), cx));
        let prompt = app.run_program.as_ref().expect("asked");
        assert_eq!(prompt.path, tool);
        assert_eq!(prompt.files, files.to_vec());
    });
}

#[test]
fn a_release_starts_no_other_program_than_the_one_named() {
    crate::app::headless_tests::with_app(|app, cx| {
        let (named, other) = (path("tools/named"), path("tools/other"));
        let files = Rc::new(vec![path("a/one.txt")]);
        app.drag_moved(&files, false, false, cx);
        for tool in [&named, &other] {
            app.program_drop
                .read
                .insert(tool.clone(), Some(Some(Rc::new(program()))));
        }
        assert!(app.drag_over_file(&named, "named", at(5.0, 5.0), cx));
        // A refresh or a scroll has put another program under the still pointer.
        assert!(!app.drop_on_program(&other, at(5.0, 5.0), cx));
        assert!(app.run_program.is_none());
    });
}

#[test]
fn a_place_that_does_not_answer_keeps_one_probe_waiting() {
    crate::app::headless_tests::with_app(|app, cx| {
        let files = Rc::new(vec![path("a/one.txt")]);
        app.drag_moved(&files, false, false, cx);
        let (first, second) = (path("silent/first.exe"), path("silent/second.exe"));
        app.drag_over_file(&first, "first.exe", at(5.0, 5.0), cx);
        app.drag_over_file(&second, "second.exe", at(5.0, 5.0), cx);
        assert_eq!(app.program_drop.probing.len(), 1);
        assert!(!app.program_drop.read.contains_key(&second));
        // The next drag waits for it too.
        app.end_program_drag();
        app.drag_moved(&files, false, false, cx);
        app.drag_over_file(&first, "first.exe", at(5.0, 5.0), cx);
        assert_eq!(app.program_drop.probing.len(), 1);
        assert!(app.program_drop.read.is_empty());
        // Another place is read meanwhile.
        app.drag_over_file(&path("tools/third.exe"), "third.exe", at(5.0, 5.0), cx);
        assert_eq!(app.program_drop.probing.len(), 2);
    });
}

#[test]
fn a_large_drag_costs_nothing_at_each_move() {
    crate::app::headless_tests::with_app(|app, cx| {
        let files = Rc::new(
            (0..10_000)
                .map(|index| path(&format!("many/file {index}.txt")))
                .collect::<Vec<_>>(),
        );
        app.drag_moved(&files, false, false, cx);
        let tools: Vec<String> = (0..50)
            .map(|index| path(&format!("tools/{index}")))
            .collect();
        for tool in &tools {
            app.program_drop
                .read
                .insert(tool.clone(), Some(Some(Rc::new(program()))));
        }
        let began = std::time::Instant::now();
        for turn in 0..100 {
            app.drag_moved(&files, false, false, cx);
            app.drag_over_file(&tools[turn % 50], "tool", at(5.0, 5.0), cx);
            assert!(app.dragged_program().is_some());
            assert!(app.program_rows().is_over(&tools[turn % 50]));
        }
        let each = began.elapsed() / 100;
        println!("each move: {each:?}");
        assert!(each < std::time::Duration::from_millis(5), "{each:?}");
    });
}

/// A program, and around it the folder shown, which takes what is released on it.
struct Cell {
    app: gpui::Entity<crate::app::OxydeApp>,
    path: Option<String>,
    moved: Rc<std::cell::Cell<bool>>,
}

impl gpui::Render for Cell {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use super::ProgramDropExt;
        use gpui::prelude::*;
        let taken = self
            .path
            .as_ref()
            .and_then(|path| self.app.read(cx).program_rows().takes(path));
        let moved = self.moved.clone();
        let source = gpui::div()
            .id("source")
            .absolute()
            .top(px(100.0))
            .size(px(40.0))
            .on_drag(
                crate::app::FileDragData {
                    paths: Rc::new(vec![path("a/one.txt")]),
                    source_pane_id: "pane".into(),
                    from_trash: false,
                },
                |_, _, _, cx| {
                    use gpui::AppContext;
                    cx.new(|_| gpui::Empty)
                },
            );
        let app = self.app.clone();
        gpui::div()
            .size_full()
            .on_drop(move |_: &crate::app::FileDragData, _, _| moved.set(true))
            .on_drag_move::<crate::app::FileDragData>(move |event, _, cx| {
                let paths = event.drag(cx).paths.clone();
                app.update(cx, |app, cx| app.drag_moved(&paths, false, false, cx));
            })
            .child(source)
            .when_some(self.path.clone(), |folder, path| {
                folder.child(gpui::div().size(px(60.0)).program_drop(
                    self.app.clone(),
                    path,
                    "tool".into(),
                    taken,
                ))
            })
            .child(super::release_guard(self.app.clone()))
    }
}

/// GPUI's own dispatch: what is released where the named program no longer is.
#[::core::prelude::v1::test]
#[ignore = "Opens a native GPUI window; run explicitly in isolation"]
fn native_release_off_the_named_program_does_nothing() {
    use gpui::*;
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _runtime = runtime.enter();
    let results = Rc::new(std::cell::RefCell::new(Vec::new()));
    let done = results.clone();
    gpui_platform::application().run(move |cx| {
        cx.set_global(crate::i18n::I18n::default());
        let app = cx.new(|cx| {
            crate::app::OxydeApp::new(Default::default(), None, false, Default::default(), cx)
        });
        app.update(cx, |app, cx| app.handle = Some(cx.entity()));
        let moved = Rc::new(std::cell::Cell::new(false));
        let options = WindowOptions {
            show: true,
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                Point::default(),
                gpui::size(px(320.0), px(240.0)),
            ))),
            ..Default::default()
        };
        let (view_app, view_moved) = (app.clone(), moved.clone());
        let window = cx
            .open_window(options, move |_, cx| {
                cx.new(|_| Cell {
                    app: view_app,
                    path: Some(path("tools/named")),
                    moved: view_moved,
                })
            })
            .unwrap();
        for tool in ["tools/named", "tools/other"] {
            app.update(cx, |app, _| {
                app.program_drop
                    .read
                    .insert(path(tool), Some(Some(Rc::new(program()))));
            });
        }
        // What is under the pointer at the release: the program named, another one put
        // there, or the folder alone.
        let cases = [Some("tools/named"), Some("tools/other"), None];
        for released in cases {
            let outcome = AnyWindowHandle::from(window)
                .update(cx, |root, window, cx| {
                    let cell = root.downcast::<Cell>().unwrap();
                    let show = |shown: Option<&str>, window: &mut Window, cx: &mut App| {
                        cell.update(cx, |cell, cx| {
                            cell.path = shown.map(path);
                            cx.notify();
                        });
                        window.draw(cx).clear(cx);
                    };
                    app.update(cx, |app, _| {
                        app.run_program = None;
                        app.program_drop.read.retain(|_, taken| taken.is_some());
                        for tool in ["tools/named", "tools/other"] {
                            app.program_drop
                                .read
                                .insert(path(tool), Some(Some(Rc::new(program()))));
                        }
                    });
                    show(Some("tools/named"), window, cx);
                    let press = MouseDownEvent {
                        button: MouseButton::Left,
                        position: at(20.0, 120.0),
                        click_count: 1,
                        ..Default::default()
                    };
                    window.dispatch_event(press.to_platform_input(), cx);
                    let mut named = None;
                    for y in [90.0, 30.0, 31.0] {
                        let step = MouseMoveEvent {
                            position: at(20.0, y),
                            pressed_button: Some(MouseButton::Left),
                            ..Default::default()
                        };
                        window.dispatch_event(step.to_platform_input(), cx);
                        // The files passed over are read in their own time.
                        app.update(cx, |app, _| {
                            for tool in ["tools/named", "tools/other"] {
                                app.program_drop
                                    .read
                                    .insert(path(tool), Some(Some(Rc::new(program()))));
                            }
                        });
                        show(Some("tools/named"), window, cx);
                        named = app.read(cx).dragged_program().map(str::to_owned);
                    }
                    show(released, window, cx);
                    let release = MouseUpEvent {
                        button: MouseButton::Left,
                        position: at(20.0, 31.0),
                        click_count: 1,
                        ..Default::default()
                    };
                    window.dispatch_event(release.to_platform_input(), cx);
                    let asked = app.read(cx).run_program.as_ref().map(|it| it.path.clone());
                    app.update(cx, |app, _| app.end_program_drag());
                    (named, asked, moved.replace(false), cx.has_active_drag())
                })
                .unwrap();
            done.borrow_mut().push(outcome);
        }
        cx.quit();
    });
    let tool = || Some("tool".to_owned());
    assert_eq!(
        *results.borrow(),
        [
            (tool(), Some(path("tools/named")), false, false),
            (tool(), None, false, false),
            (tool(), None, false, false),
        ]
    );
}
