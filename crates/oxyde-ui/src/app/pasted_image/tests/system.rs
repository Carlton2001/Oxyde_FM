//! The image Paste takes from Windows' clipboard, and the file it writes.
use super::*;
use crate::app::{headless_tests::with_app_until, OxydeApp};
use crate::i18n::{I18n, Language};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// A clipboard holding `files`, or what `picture` gives, or files only the system pastes.
#[derive(Default)]
struct Held {
    files: Vec<String>,
    picture: Option<fn() -> std::io::Result<ClipboardPicture>>,
    system: bool,
}

impl FileClipboard for Held {
    fn set_files(&self, _: Vec<String>, _: bool) -> Result<bool, String> {
        unreachable!()
    }
    fn get_files(&self, _: Option<String>) -> Result<(Vec<String>, bool), String> {
        Ok((self.files.clone(), false))
    }
    fn has_file_format(&self) -> bool {
        !self.files.is_empty()
    }
    fn paste_with_system(&self, _: &str) -> Result<bool, String> {
        Ok(self.system)
    }
    fn has_image_format(&self) -> bool {
        self.picture.is_some()
    }
    fn image(&self, limit: usize) -> std::io::Result<Option<ClipboardPicture>> {
        assert_eq!(limit, IMAGE_LIMIT);
        self.picture.map(|picture| picture()).transpose()
    }
}

/// The smallest bytes taken for a PNG.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n....IEND\xae\x42\x60\x82";

fn holding(picture: fn() -> std::io::Result<ClipboardPicture>) -> Held {
    Held {
        picture: Some(picture),
        ..Default::default()
    }
}

fn a_png() -> Held {
    holding(|| Ok(ClipboardPicture::Png(PNG.to_vec())))
}

/// A bitmap of `header` bytes whose colors are masks when it has some, then `rest`.
fn dib(header: u32, size: (i32, i32), bits: u16, masks: &[u32], rest: &[u8]) -> Vec<u8> {
    let mut dib = Vec::new();
    dib.extend(header.to_le_bytes());
    dib.extend(size.0.to_le_bytes());
    dib.extend(size.1.to_le_bytes());
    dib.extend(1_u16.to_le_bytes());
    dib.extend(bits.to_le_bytes());
    dib.extend(if masks.is_empty() { 0_u32 } else { 3 }.to_le_bytes());
    dib.resize(40, 0);
    dib.extend(masks.iter().flat_map(|mask| mask.to_le_bytes()));
    if header > 40 {
        dib.resize(header as usize, 0);
    }
    dib.extend(rest);
    dib
}

const MASKS: [u32; 4] = [0xff0000, 0xff00, 0xff, 0xff000000];

fn pixels(dib: Vec<u8>) -> (bool, Vec<[u8; 4]>) {
    let png = png(dib).unwrap();
    assert_eq!(png_end(&png), Some(png.len()));
    let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap();
    let transparent = image.color().has_alpha();
    let pixels = image.into_rgba8().pixels().map(|pixel| pixel.0).collect();
    (transparent, pixels)
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

#[::core::prelude::v1::test]
fn bitmaps_are_read_whatever_their_depth_and_the_order_of_their_rows() {
    // Blue is the first row stored, thus the bottom one unless the height is negative.
    let rows = [255, 0, 0, 0, 0, 0, 255, 0];
    assert_eq!(
        pixels(dib(40, (1, 2), 24, &[], &rows)),
        (false, vec![RED, BLUE])
    );
    assert_eq!(
        pixels(dib(40, (1, -2), 24, &[], &rows)),
        (false, vec![BLUE, RED])
    );
    // What the fourth byte holds means nothing without a mask.
    assert_eq!(
        pixels(dib(40, (1, 2), 32, &[], &rows)),
        (false, vec![RED, BLUE])
    );
    assert_eq!(
        pixels(dib(40, (1, 2), 32, &MASKS[..3], &rows)),
        (false, vec![RED, BLUE])
    );
    let palette = [255, 0, 0, 0, 0, 0, 255, 0];
    let mut indexed = dib(
        40,
        (1, 2),
        8,
        &[],
        &[&palette[..], &[0, 0, 0, 0, 1, 0, 0, 0]].concat(),
    );
    indexed[32] = 2;
    assert_eq!(pixels(indexed), (false, vec![RED, BLUE]));
}

#[::core::prelude::v1::test]
fn transparency_is_kept_and_an_alpha_channel_left_empty_is_not_one() {
    let half = [255, 0, 0, 128, 0, 0, 255, 255];
    let empty = [255, 0, 0, 0, 0, 0, 255, 0];
    let repeated: Vec<u8> = MASKS[..3]
        .iter()
        .flat_map(|mask| mask.to_le_bytes())
        .collect();
    // With the masks after the header too, and without them.
    for before in [&repeated[..], &[]] {
        let dib = |rows: &[u8]| dib(124, (1, 2), 32, &MASKS, &[before, rows].concat());
        assert_eq!(pixels(dib(&half)), (true, vec![RED, [0, 0, 255, 128]]));
        assert_eq!(pixels(dib(&empty)), (false, vec![RED, BLUE]));
    }
}

#[::core::prelude::v1::test]
fn a_bitmap_cut_off_or_announcing_too_much_is_refused_without_a_panic() {
    let whole = dib(124, (1, 2), 32, &MASKS, &[7; 8]);
    for length in 0..whole.len() {
        assert!(png(whole[..length].to_vec()).is_err(), "{length}");
    }
    let huge = png(dib(40, (60_000, 60_000), 24, &[], &[0; 64])).unwrap_err();
    assert_eq!(huge.kind(), ErrorKind::FileTooLarge);
}

fn refused(held: &Held, refused: bool) -> Message {
    read(held, refused).err().expect("a refusal")
}

#[::core::prelude::v1::test]
fn what_is_pasted_is_a_whole_png_or_the_reason_why_not() {
    // The system's allocation may be longer than the file.
    let padded = holding(|| Ok(ClipboardPicture::Png([PNG, &[0; 9]].concat())));
    let Ok(Offered::Image(NewItem::Image { bytes, extension })) = read(&padded, false) else {
        panic!("no image")
    };
    assert_eq!((&bytes[..], extension), (PNG, "png"));

    let cut = holding(|| Ok(ClipboardPicture::Png(PNG[..PNG.len() - 4].to_vec())));
    assert_eq!(refused(&cut, false), Message::PasteImageUnreadable);
    let busy = holding(|| Err(ErrorKind::TimedOut.into()));
    assert_eq!(refused(&busy, false), Message::PasteNoAnswer);
    let large = holding(|| Err(ErrorKind::FileTooLarge.into()));
    assert_eq!(refused(&large, false), Message::PasteImageTooLarge);
    assert_eq!(refused(&a_png(), true), Message::PasteImageRefused);
    for refused in [false, true] {
        let nothing = read(&Held::default(), refused);
        assert!(matches!(nothing, Ok(Offered::Nothing)));
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Pastes what `held` holds into `target`: whether the history would undo something, and
/// the notices told.
fn paste(held: Held, target: &Path, as_link: bool) -> (bool, Vec<String>) {
    let target = target.to_string_lossy().into_owned();
    let seen = Rc::new(RefCell::new((false, Vec::new())));
    let result = seen.clone();
    with_app_until(move |app, cx| {
        app.handle = Some(cx.entity());
        cx.set_global(I18n::for_language(Language::English));
        app.paste_from(Box::leak(Box::new(held)), target, as_link, cx);
        let app = cx.entity();
        // Asserted by the caller: a panic within the loop would end the whole test run.
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            app.update(cx, |app: &mut OxydeApp, _| {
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

#[::core::prelude::v1::test]
fn pasting_an_image_writes_it_under_the_first_free_name() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path();
    std::fs::write(folder.join("Pasted image.png"), b"the user's").unwrap();

    let (recorded, told) = paste(a_png(), folder, false);

    assert_eq!(names(folder), ["Pasted image (1).png", "Pasted image.png"]);
    let written = std::fs::read(folder.join("Pasted image (1).png")).unwrap();
    assert_eq!(written, PNG);
    assert!(recorded, "{told:?}");
}

#[::core::prelude::v1::test]
fn files_win_over_an_image_and_a_shortcut_takes_none() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("held.txt");
    std::fs::write(&source, b"x").unwrap();
    let folder = root.path().join("into");
    std::fs::create_dir(&folder).unwrap();

    paste(a_png(), &folder, true);
    let system = Held {
        system: true,
        ..a_png()
    };
    paste(system, &folder, false);
    assert!(names(&folder).is_empty());

    let files = Held {
        files: vec![source.to_string_lossy().into_owned()],
        ..a_png()
    };
    paste(files, &folder, false);
    assert_eq!(names(&folder), ["held.txt"]);
}

#[::core::prelude::v1::test]
fn a_paste_asked_before_a_copy_failed_takes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("held.txt");
    std::fs::write(&source, b"x").unwrap();
    let folder = root.path().join("into");
    std::fs::create_dir(&folder).unwrap();
    let held = || {
        let files = vec![source.to_string_lossy().into_owned()];
        let held = Held {
            files,
            ..Default::default()
        };
        &*Box::leak(Box::new(held))
    };
    let (early, late) = (held(), held());
    let target = folder.to_string_lossy().into_owned();
    let pasted = Rc::new(RefCell::new(Vec::new()));
    let seen = pasted.clone();
    let shown = folder.clone();
    with_app_until(move |app, cx| {
        app.handle = Some(cx.entity());
        let gate = app.clipboard_gate.clone();
        let app = cx.entity();
        cx.spawn(async move |_, cx| {
            let copying = gate.lock().await;
            app.update(cx, |app: &mut OxydeApp, cx| {
                app.paste_from(early, target.clone(), false, cx);
            });
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            gate.copy_failed();
            drop(copying);
            cx.background_executor().timer(Duration::from_secs(1)).await;
            seen.borrow_mut().push(names(&shown));
            // Asked again once the failure was told, it pastes what there is.
            app.update(cx, |app: &mut OxydeApp, cx| {
                app.paste_from(late, target, false, cx);
            });
            cx.background_executor().timer(Duration::from_secs(3)).await;
            seen.borrow_mut().push(names(&shown));
        })
    });
    assert_eq!(*pasted.borrow(), [vec![], vec!["held.txt".to_string()]]);
}

#[::core::prelude::v1::test]
fn no_image_is_written_into_an_archive() {
    let root = tempfile::tempdir().unwrap();
    // The end record alone: an empty ZIP.
    let archive = root.path().join("empty.zip");
    std::fs::write(&archive, [&b"PK\x05\x06"[..], &[0; 18]].concat()).unwrap();

    let (recorded, told) = paste(a_png(), &archive, false);

    assert_eq!(names(root.path()), ["empty.zip"]);
    assert!(!recorded);
    let refused = I18n::for_language(Language::English).text(Message::PasteImageRefused);
    assert_eq!(told, [refused.to_string()]);
}
