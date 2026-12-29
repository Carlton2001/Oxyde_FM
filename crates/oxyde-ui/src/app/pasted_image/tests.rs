//! What Paste takes from the clipboard when it holds no file, and the file it writes.
use super::super::headless_tests::with_app_until;
use super::*;
use crate::app::OxydeApp;
use crate::i18n::{I18n, I18nContext, Language};
use crate::platform::{
    Administrator, AdministratorError, BatchControl, BatchOutcome, ProtectedCopy, ProtectedRemoval,
};
use gpui::Context;
use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// The smallest bytes taken for a PNG.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n....IEND\xae\x42\x60\x82";

/// An owner offering `types`, each with its data or the failure of reading it.
struct Owner {
    types: Vec<(&'static str, Result<Vec<u8>, ErrorKind>)>,
    own: bool,
}

impl Owner {
    fn new(types: Vec<(&'static str, Result<Vec<u8>, ErrorKind>)>) -> Self {
        Self { types, own: false }
    }
}

impl ClipboardSource for Owner {
    fn owned(&self) -> bool {
        self.own
    }

    fn types(&self) -> io::Result<Vec<String>> {
        Ok(self.types.iter().map(|(name, _)| (*name).into()).collect())
    }

    fn read(&self, mime_type: &str, limit: usize) -> io::Result<Vec<u8>> {
        let (_, data) = self
            .types
            .iter()
            .find(|(name, _)| *name == mime_type)
            .ok_or(ErrorKind::NotFound)?;
        let data = data.clone().map_err(io::Error::from)?;
        if data.len() > limit {
            return Err(ErrorKind::FileTooLarge.into());
        }
        Ok(data)
    }
}

fn offered(owner: &Owner, refused: bool) -> Result<Offered, Message> {
    let clipboard = crate::platform::platform().file_clipboard();
    read(owner, clipboard, Some(refused))
}

fn image(offer: Result<Offered, Message>) -> (Vec<u8>, &'static str) {
    match offer {
        Ok(Offered::Image(NewItem::Image { bytes, extension })) => (bytes.to_vec(), extension),
        _ => panic!("no image"),
    }
}

fn refusal(offer: Result<Offered, Message>) -> Message {
    offer.err().expect("a refusal")
}

#[::core::prelude::v1::test]
fn png_is_preferred_and_text_beside_it_does_not_matter() {
    let owner = Owner::new(vec![
        ("text/html", Ok(b"<img>".to_vec())),
        ("image/jpeg", Ok(b"\xff\xd8\xff\xe0".to_vec())),
        ("image/png", Ok(PNG.to_vec())),
        ("UTF8_STRING", Ok(b"caption".to_vec())),
    ]);

    assert_eq!(image(offered(&owner, false)), (PNG.to_vec(), "png"));
}

#[::core::prelude::v1::test]
fn another_format_keeps_its_bytes_and_extension() {
    let jpeg = b"\xff\xd8\xff\xe0 data".to_vec();
    let owner = Owner::new(vec![("image/jpeg", Ok(jpeg.clone()))]);

    assert_eq!(image(offered(&owner, false)), (jpeg, "jpg"));
    for (extension, bytes) in [
        ("gif", b"GIF89a".to_vec()),
        ("bmp", [b"BM".to_vec(), vec![0; 30]].concat()),
        ("tiff", b"II*\0....".to_vec()),
        ("webp", b"RIFF\x04\0\0\0WEBP".to_vec()),
        ("avif", b"\0\0\0\x1cftypavif".to_vec()),
    ] {
        assert!(recognized(extension, &bytes), "{extension}");
        assert!(!recognized(extension, b"<html>"), "{extension}");
    }
}

#[::core::prelude::v1::test]
fn what_is_not_the_image_announced_or_not_whole_is_not_written() {
    for bytes in [
        Vec::new(),
        b"<html>".to_vec(),
        // Cut off before the last chunk.
        PNG[..PNG.len() - 4].to_vec(),
    ] {
        let owner = Owner::new(vec![("image/png", Ok(bytes))]);
        assert_eq!(
            refusal(offered(&owner, false)),
            Message::PasteImageUnreadable
        );
    }
}

#[::core::prelude::v1::test]
fn a_silent_owner_and_too_large_an_image_are_told() {
    for (kind, message) in [
        (ErrorKind::TimedOut, Message::PasteNoAnswer),
        (ErrorKind::FileTooLarge, Message::PasteImageTooLarge),
        (ErrorKind::NotFound, Message::PasteImageUnreadable),
    ] {
        let owner = Owner::new(vec![("image/png", Err(kind))]);
        assert_eq!(refusal(offered(&owner, false)), message);
    }
    let owner = Owner::new(vec![("image/png", Ok(PNG.to_vec()))]);
    assert_eq!(refusal(offered(&owner, true)), Message::PasteImageRefused);
}

#[::core::prelude::v1::test]
fn no_image_among_the_types_is_nothing() {
    let owner = Owner::new(vec![("image/svg+xml", Ok(b"<svg/>".to_vec()))]);

    assert!(!offers_image(&owner.types().unwrap()));
    assert!(matches!(offered(&owner, false), Ok(Offered::Nothing)));
}

#[::core::prelude::v1::test]
fn files_offered_beside_an_image_win_over_it() {
    let files = |own| Owner {
        types: vec![
            ("image/png", Ok(PNG.to_vec())),
            ("text/uri-list", Ok(b"file:///tmp/a%20b.png\r\n".to_vec())),
        ],
        own,
    };

    let Ok(Offered::Files(paths, cut)) = offered(&files(false), false) else {
        panic!("no files")
    };
    assert_eq!((paths, cut), (vec!["/tmp/a b.png".to_owned()], false));
    // Oxyde's own files are its file clipboard's to give, not to be pasted again.
    assert_eq!(image(offered(&files(true), false)).1, "png");
    // A web address is no file.
    let web = Owner::new(vec![
        ("image/png", Ok(PNG.to_vec())),
        (
            "text/uri-list",
            Ok(b"https://example.org/a.png\r\n".to_vec()),
        ),
    ]);
    assert_eq!(image(offered(&web, false)).1, "png");
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Runs `test`, waits for what it started and gives whether the history would undo
/// something and the notices told.
fn pasting(
    test: impl FnOnce(&mut OxydeApp, &mut Context<OxydeApp>) + 'static,
) -> (bool, Vec<String>) {
    let seen = Rc::new(RefCell::new((false, Vec::new())));
    let result = seen.clone();
    with_app_until(move |app, cx| {
        app.handle = Some(cx.entity());
        cx.set_global(I18n::for_language(Language::English));
        test(app, cx);
        let app = cx.entity();
        // Asserted by the caller: a panic within the loop would end the whole test run.
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            app.update(cx, |app, _| {
                *result.borrow_mut() = (
                    app.history.summary().undo.is_some(),
                    app.toasts
                        .iter()
                        .map(|toast| toast.detail.clone())
                        .collect(),
                );
            });
        })
    });
    let seen = seen.borrow().clone();
    seen
}

/// Pastes what `types` offer into `target`.
fn paste(
    types: Vec<(&'static str, Result<Vec<u8>, ErrorKind>)>,
    target: &Path,
) -> (bool, Vec<String>) {
    let source: Arc<dyn ClipboardSource> = Arc::new(Owner::new(types));
    let target = target.to_string_lossy().into_owned();
    pasting(move |app, cx| app.paste_from(Some(source), target, false, cx))
}

#[::core::prelude::v1::test]
fn pasting_an_image_writes_it_under_the_first_free_name() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path();
    std::fs::write(folder.join("Pasted image.png"), b"the user's").unwrap();

    let (recorded, told) = paste(vec![("image/png", Ok(PNG.to_vec()))], folder);

    assert_eq!(names(folder), ["Pasted image (1).png", "Pasted image.png"]);
    assert_eq!(
        std::fs::read(folder.join("Pasted image (1).png")).unwrap(),
        PNG
    );
    assert!(recorded, "{told:?}");
}

#[::core::prelude::v1::test]
fn a_silent_owner_leaves_no_file_and_is_told() {
    let root = tempfile::tempdir().unwrap();

    let (recorded, told) = paste(vec![("image/png", Err(ErrorKind::TimedOut))], root.path());

    assert!(names(root.path()).is_empty());
    assert!(!recorded);
    let silent = I18n::for_language(Language::English).text(Message::PasteNoAnswer);
    assert_eq!(told, [silent.to_string()]);
}

#[::core::prelude::v1::test]
fn pasting_files_beside_an_image_copies_the_files() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("held.txt");
    std::fs::write(&source, b"x").unwrap();
    let folder = root.path().join("into");
    std::fs::create_dir(&folder).unwrap();
    let list = format!("file://{}\r\n", source.display());

    paste(
        vec![
            ("image/png", Ok(PNG.to_vec())),
            ("text/uri-list", Ok(list.into_bytes())),
        ],
        &folder,
    );

    assert_eq!(names(&folder), ["held.txt"]);
}

#[::core::prelude::v1::test]
fn no_image_is_written_into_an_archive() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path();
    // The end record alone: an empty ZIP.
    let archive = folder.join("empty.zip");
    std::fs::write(&archive, [&b"PK\x05\x06"[..], &[0; 18]].concat()).unwrap();

    let (recorded, told) = paste(vec![("image/png", Ok(PNG.to_vec()))], &archive);

    assert_eq!(names(folder), ["empty.zip"]);
    assert!(!recorded);
    let refused = I18n::for_language(Language::English).text(Message::PasteImageRefused);
    assert_eq!(told, [refused.to_string()]);
}

#[::core::prelude::v1::test]
fn paste_is_offered_for_an_image_only_where_one_can_be_written() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let result = seen.clone();
    pasting(move |app, _| {
        let pane = app.state.active_pane_id.clone();
        app.clipboard_has_image = true;
        app.clipboard_has_files = false;
        *result.borrow_mut() = ["/tmp", "trash://", "search://x", "__network_vincinity__"]
            .map(|folder| app.offers_paste(&pane, folder))
            .into();
    });

    assert_eq!(*seen.borrow(), [true, false, false, false]);
}

/// Creates the file asked for with the user's rights, and keeps the mode of the folder
/// it was handed from.
#[derive(Default)]
struct Elevated(std::sync::atomic::AtomicU32);

impl Administrator for Elevated {
    fn create_folder(&self, _: &Path) -> Result<PathBuf, AdministratorError> {
        unreachable!()
    }
    fn create_file(
        &self,
        path: &Path,
        contents: Option<&Path>,
    ) -> Result<PathBuf, AdministratorError> {
        use std::os::unix::fs::PermissionsExt;
        let contents = contents.expect("the image");
        let folder = std::fs::metadata(contents.parent().expect("a folder"))?;
        self.0.store(
            folder.permissions().mode(),
            std::sync::atomic::Ordering::Relaxed,
        );
        std::fs::copy(contents, path)?;
        Ok(path.to_path_buf())
    }
    fn rename(&self, _: &Path, _: &Path, _: bool) -> Result<PathBuf, AdministratorError> {
        unreachable!()
    }
    fn remove_empty_folder(&self, _: &Path) -> Result<(), AdministratorError> {
        unreachable!()
    }
    fn copy_files(&self, _: Vec<ProtectedCopy>, _: &Arc<BatchControl>) -> Vec<BatchOutcome> {
        unreachable!()
    }
    fn remove_files(&self, _: Vec<ProtectedRemoval>, _: &Arc<BatchControl>) -> Vec<BatchOutcome> {
        unreachable!()
    }
    fn replace_file(&self, _: &Path, _: &Path) -> Result<(), AdministratorError> {
        unreachable!()
    }
}

#[::core::prelude::v1::test]
fn an_administrator_writes_the_image_under_the_first_free_name() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("Pasted image.png"), b"the user's").unwrap();
    let item = NewItem::Image {
        bytes: PNG.into(),
        extension: "png",
    };

    let elevated = Elevated::default();

    let made = item.create_as_administrator(root.path(), Language::English, &elevated);

    assert!(made.is_ok());
    assert_eq!(
        names(root.path()),
        ["Pasted image (1).png", "Pasted image.png"]
    );
    assert_eq!(
        std::fs::read(root.path().join("Pasted image (1).png")).unwrap(),
        PNG
    );
    let mode = elevated.0.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(mode & 0o077, 0);
}

/// Another file manager's list of the files `verb`, with no image beside.
fn file_list(verb: &str, file: &Path) -> Vec<(&'static str, Result<Vec<u8>, ErrorKind>)> {
    let list = format!("{verb}\nfile://{}", file.display());
    vec![
        ("x-special/gnome-copied-files", Ok(list.into_bytes())),
        ("UTF8_STRING", Ok(file.display().to_string().into_bytes())),
    ]
}

/// A folder holding a file another application copied, and an empty one to paste into.
fn offered_file() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let (from, to) = (root.path().join("from"), root.path().join("to"));
    std::fs::create_dir(&from).unwrap();
    std::fs::create_dir(&to).unwrap();
    std::fs::write(from.join("a.txt"), b"theirs").unwrap();
    (root, from.join("a.txt"), to)
}

#[::core::prelude::v1::test]
fn files_another_file_manager_copied_are_copied() {
    let (_root, file, to) = offered_file();

    let (_, told) = paste(file_list("copy", &file), &to);

    assert_eq!(names(&to), ["a.txt"], "{told:?}");
    assert!(file.exists());
}

#[::core::prelude::v1::test]
fn files_another_file_manager_cut_are_moved() {
    let (_root, file, to) = offered_file();

    let (_, told) = paste(file_list("cut", &file), &to);

    assert_eq!(names(&to), ["a.txt"], "{told:?}");
    assert!(!file.exists());
}

#[::core::prelude::v1::test]
fn paste_as_link_links_to_the_files_another_application_offers() {
    let (_root, file, to) = offered_file();
    let source: Arc<dyn ClipboardSource> = Arc::new(Owner::new(file_list("copy", &file)));
    let target = to.to_string_lossy().into_owned();

    let (_, told) = pasting(move |app, cx| app.paste_from(Some(source), target, true, cx));

    let made = names(&to);
    assert_eq!(made.len(), 1, "{told:?}");
    assert_eq!(std::fs::read_link(to.join(&made[0])).unwrap(), file);
}

#[::core::prelude::v1::test]
fn a_silent_owner_of_files_is_told_and_paste_as_link_takes_no_image() {
    let root = tempfile::tempdir().unwrap();
    let silent = Owner::new(vec![("text/uri-list", Err(ErrorKind::TimedOut))]);
    assert_eq!(refusal(offered(&silent, false)), Message::PasteNoAnswer);

    let image = Owner::new(vec![("image/png", Ok(PNG.to_vec()))]);
    let source: Arc<dyn ClipboardSource> = Arc::new(image);
    let target = root.path().to_string_lossy().into_owned();
    let (_, told) = pasting(move |app, cx| app.paste_from(Some(source), target, true, cx));
    assert!(names(root.path()).is_empty(), "{told:?}");
}

/// Whether the background menu of a writable folder dims Paste, with nothing to paste as
/// last looked at, `unknown` saying whether the clipboard's types could then be told.
fn background_paste_dimmed(unknown: Option<bool>) -> bool {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_string_lossy().into_owned();
    let dimmed = Rc::new(std::cell::Cell::new(None));
    let result = dimmed.clone();
    with_app_until(move |app, cx| {
        cx.set_global(I18n::for_language(Language::English));
        let pane = app.state.active_pane_id.clone();
        app.state
            .find_pane_mut(&pane)
            .unwrap()
            .active_tab_mut()
            .path = path;
        app.clipboard_has_files = false;
        app.clipboard_has_image = false;
        if let Some(unknown) = unknown {
            app.clipboard_unknown = unknown;
        }
        let items = crate::components::pane_context_menu_items(cx.i18n(), cx.entity(), pane, app);
        let paste = cx.i18n().text(Message::Paste);
        result.set(
            items
                .iter()
                .find(|item| item.label == paste.as_ref())
                .map(|item| item.is_dimmed),
        );
        std::future::ready(())
    });
    dimmed.get().expect("a Paste entry")
}

#[::core::prelude::v1::test]
fn a_menu_does_not_dim_paste_on_doubt() {
    // Right-clicked straight after a copy elsewhere: what was last seen may be gone.
    assert!(!background_paste_dimmed(None));
    assert!(!background_paste_dimmed(Some(true)));
    assert!(background_paste_dimmed(Some(false)));
}
