//! What the link actions leave alone: what the trash holds, what a filter hides.
use super::super::headless_tests::with_app_until;
use super::*;
use crate::app::administered::AdministeredWork;
use oxyde_platform_api::models::FileEntry;
use std::time::Duration;

/// A folder of a trash of this test's own, with `held.txt` in it.
struct Trashed {
    folder: PathBuf,
    #[cfg(windows)]
    _root: tempfile::TempDir,
}

impl Trashed {
    fn new(name: &str) -> Self {
        #[cfg(windows)]
        let (folder, _root) = {
            let root = tempfile::tempdir().unwrap();
            (root.path().join(r"$Recycle.Bin\S-1-5-test"), root)
        };
        #[cfg(unix)]
        let folder = {
            let trash = dirs::data_dir().unwrap().join("Trash");
            std::fs::create_dir_all(trash.join("info")).unwrap();
            trash.join(format!("files/oxyde-{name}-{}", std::process::id()))
        };
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("held.txt"), name).unwrap();
        Self {
            folder,
            #[cfg(windows)]
            _root,
        }
    }
}

#[cfg(unix)]
impl Drop for Trashed {
    fn drop(&mut self) {
        // Made by this test under a name of its own.
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// A folder holding `a.txt` and `b.txt`.
fn two_files() -> (tempfile::TempDir, PathBuf, [PathBuf; 2]) {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().to_path_buf();
    let files = ["a.txt", "b.txt"].map(|name| folder.join(name));
    for file in &files {
        std::fs::write(file, b"x").unwrap();
    }
    (root, folder, files)
}

/// Shows `files` of `folder` in the active tab, all selected.
fn select(app: &mut OxydeApp, folder: &str, files: &[PathBuf], filter: &str) {
    let tab = app.state.active_tab_mut().unwrap();
    tab.path = folder.to_owned();
    tab.files = std::sync::Arc::new(
        files
            .iter()
            .map(|path| FileEntry {
                path: text(path),
                name: path.file_name().unwrap().to_string_lossy().into_owned(),
                ..Default::default()
            })
            .collect(),
    );
    tab.selected_paths = files.iter().map(|path| text(path)).collect();
    tab.filter_name = filter.to_owned();
    tab.update_cache();
}

/// Runs `test` on an app and waits for what it started. Whether the history records a change.
fn recorded(test: impl FnOnce(&mut OxydeApp, &mut Context<OxydeApp>) + 'static) -> bool {
    let recorded = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = recorded.clone();
    with_app_until(move |app, cx| {
        app.handle = Some(cx.entity());
        cx.set_global(I18n::for_language(Language::English));
        test(app, cx);
        let history = app.history.clone();
        let executor = cx.background_executor().clone();
        // Asserted by the caller: a panic within the loop would end the whole test run.
        async move {
            executor.timer(Duration::from_secs(1)).await;
            seen.set(history.summary().undo.is_some());
        }
    });
    recorded.get()
}

#[::core::prelude::v1::test]
fn nothing_is_linked_in_the_trash_or_to_what_it_holds() {
    let trash = Trashed::new("trash-paths");
    let held = trash.folder.join("held.txt");
    let inside = trash.folder.clone();
    let (_root, folder, [plain, _]) = two_files();
    let (trashed, outside) = (text(&held), folder.clone());

    let recorded = recorded(move |app, cx| {
        // Beside an item, a paste or a drop of it elsewhere, one into the trash.
        app.create_links_beside(vec![trashed.clone()], cx);
        app.create_links_into(vec![trashed.clone()], text(&outside), cx);
        app.create_links_into(vec![text(&plain)], text(&inside), cx);
        // Dragged out of the trash with Ctrl+Shift.
        app.drag_modifier_link = true;
        app.execute_file_drop(vec![trashed], text(&outside), cx);
    });

    assert_eq!(names(&trash.folder), ["held.txt"]);
    assert_eq!(names(&folder), ["a.txt", "b.txt"]);
    assert!(!recorded);
}

/// The entries of the Trash carry the paths where they are held.
#[::core::prelude::v1::test]
fn the_key_does_nothing_on_the_trash_tab() {
    let (_root, folder, files) = two_files();

    let recorded = recorded(move |app, cx| {
        select(app, "trash://", &files, "");
        app.create_links_of_selection(cx);
    });

    assert_eq!(names(&folder), ["a.txt", "b.txt"]);
    assert!(!recorded);
}

#[::core::prelude::v1::test]
fn a_selected_item_a_filter_hides_gets_no_link() {
    let (_root, folder, files) = two_files();
    let shown = text(&folder);

    let recorded = recorded(move |app, cx| {
        select(app, &shown, &files, "a.txt");
        app.create_links_of_selection(cx);
    });

    assert!(recorded);
    assert_eq!(names(&folder).len(), 3, "{:?}", names(&folder));
}

#[::core::prelude::v1::test]
fn the_menu_row_leaves_what_a_filter_hides_alone() {
    let (_root, folder, files) = two_files();
    let (shown, clicked) = (text(&folder), text(&files[0]));

    let recorded = recorded(move |app, cx| {
        select(app, &shown, &files, "a.txt");
        app.create_links_of_clicked(&clicked, cx);
    });

    assert!(recorded);
    assert_eq!(names(&folder).len(), 3, "{:?}", names(&folder));
}

/// Outlook or a ZIP folder offer files that only the system can paste.
#[::core::prelude::v1::test]
fn paste_as_link_says_when_the_files_offered_cannot_be_linked() {
    let (_root, folder, _) = two_files();
    let target = text(&folder);
    let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let toasts = said.clone();

    recorded(move |app, cx| {
        // An empty clipboard offers nothing: nothing is said.
        app.clipboard_has_files = false;
        app.link_pasted(Vec::new(), target.clone(), cx);
        app.clipboard_has_files = true;
        app.link_pasted(Vec::new(), target, cx);
        *toasts.borrow_mut() = app
            .toasts
            .iter()
            .map(|toast| toast.detail.clone())
            .collect();
    });

    let impossible = I18n::for_language(Language::English).text(Message::LinkImpossible);
    assert_eq!(*said.borrow(), [impossible.to_string()]);
}

/// One is made, one is in a folder of the system, and one fails for good or not.
#[::core::prelude::v1::test]
fn the_failure_of_a_link_is_told_while_another_is_asked_about() {
    let system = PathBuf::from(if cfg!(windows) { r"C:\Windows" } else { "/usr" });
    // Never where the test itself could write.
    if !platform().administrator_reach(addition(&system)) {
        return;
    }
    for fails in [true, false] {
        let (_root, folder, [target, _]) = two_files();
        let request = |folder: PathBuf| LinkRequest {
            target: target.clone(),
            folder,
            label: None,
            place: None,
        };
        let mut requests = vec![request(system.clone()), request(folder.clone())];
        requests.extend(fails.then(|| request(folder.join("missing"))));
        let linked = make(&requests, Language::English, None).ok().unwrap();
        assert_eq!((linked.made.len(), linked.refused.len()), (1, 1));
        let told = std::rc::Rc::new(std::cell::RefCell::new(None));
        let seen = told.clone();
        with_app_until(move |app, cx| {
            let entity = cx.entity();
            app.handle = Some(entity.clone());
            app.create_links(requests, false, cx);
            let mut later = cx.to_async();
            let executor = cx.background_executor().clone();
            // Asserted outside: a panic within the loop would end the whole test run.
            async move {
                executor.timer(Duration::from_secs(1)).await;
                let now = entity.update(&mut later, |app, _| {
                    (app.administrator_prompts.len(), app.toasts.len())
                });
                *seen.borrow_mut() = Some(now);
            }
        });
        assert_eq!(*told.borrow(), Some((1, usize::from(fails))));
    }
}

#[::core::prelude::v1::test]
fn links_refused_in_several_folders_name_none_in_the_question() {
    let request = |folder: &str| LinkRequest {
        target: std::env::temp_dir().join("a"),
        folder: folder.into(),
        label: None,
        place: None,
    };
    let place = |folders: &[&str]| {
        AdministeredWork::Link {
            requests: folders.iter().map(|folder| request(folder)).collect(),
        }
        .place()
    };
    assert_eq!(place(&["/one", "/one"]), Some(PathBuf::from("/one")));
    assert_eq!(place(&["/one", "/two"]), None);
}
