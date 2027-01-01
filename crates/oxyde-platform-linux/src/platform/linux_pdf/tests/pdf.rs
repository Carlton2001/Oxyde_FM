use super::*;

/// Red pages of `(width, height, rotation)` in points.
pub(super) fn write_pdf(path: &Path, pages: &[(u32, u32, u32)]) {
    let contents = pages
        .iter()
        .map(|(width, height, _)| format!("1 0 0 rg 0 0 {width} {height} re f\n"))
        .collect::<Vec<_>>();
    write_pages(path, pages, &contents);
}

/// Pages of `(width, height, rotation)` drawing `contents`, with Helvetica as /F1.
pub(super) fn write_pages(path: &Path, pages: &[(u32, u32, u32)], contents: &[String]) {
    let kids: Vec<String> = (0..pages.len())
        .map(|index| format!("{} 0 R", 3 + index * 2))
        .collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ),
    ];
    for (index, ((width, height, rotation), content)) in pages.iter().zip(contents).enumerate() {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Rotate {rotation} /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> /Contents {} 0 R >>", 4 + index * 2));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    std::fs::write(path, pdf).unwrap();
}

/// A folder, and Poppler for one test at a time: it makes the color profiles it shares at
/// first use, without a lock, and two threads there free one twice. A worker has one thread.
struct Alone {
    directory: tempfile::TempDir,
    _poppler: std::sync::MutexGuard<'static, ()>,
}

fn alone() -> Alone {
    static POPPLER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    Alone {
        directory: tempfile::tempdir().unwrap(),
        _poppler: POPPLER
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    }
}

/// The document is released first, as the caller names it last.
fn document(pages: &[(u32, u32, u32)]) -> (Alone, Document) {
    let alone = alone();
    let path = alone.directory.path().join("pages.pdf");
    write_pdf(&path, pages);
    let document = Document::open(&path).unwrap();
    (alone, document)
}

#[test]
fn pages_render_as_premultiplied_bgra_within_the_requested_side() {
    let (_alone, document) = document(&[(72, 144, 0), (144, 72, 0)]);
    let first = document.render(0, 1024).unwrap();
    assert_eq!(first.dimensions(), (512, 1024));
    // Red is B, G, R, A in the UI's byte order.
    assert_eq!(first.get_pixel(256, 512).0, [0, 0, 255, 255]);
    assert_eq!(document.render(1, 128).unwrap().dimensions(), (128, 64));
}

#[test]
fn sizes_and_pixels_follow_page_rotation() {
    let (_alone, document) = document(&[(72, 144, 90)]);
    assert_eq!(document.sizes().unwrap(), "144 72\n");
    let page = document.render(0, 128).unwrap();
    assert_eq!(page.dimensions(), (128, 64));
    assert_eq!(page.get_pixel(64, 32).0, [0, 0, 255, 255]);
}

/// "Hello" near the top left and "world" below it, on a 200 × 100 pt page.
fn text_document(rotation: u32) -> (Alone, Document) {
    let alone = alone();
    let path = alone.directory.path().join("text.pdf");
    let content = "BT /F1 10 Tf 20 80 Td (Hello) Tj 0 -40 Td (world) Tj ET\n".to_string();
    write_pages(&path, &[(200, 100, rotation)], &[content]);
    let document = Document::open(&path).unwrap();
    (alone, document)
}

#[test]
fn page_text_comes_with_one_box_per_character_from_the_top_left() {
    let (_alone, document) = text_document(0);
    let page = document.text(0).unwrap();
    assert_eq!(page.text.trim_end(), "Hello\nworld");
    assert_eq!(page.boxes.len(), page.text.chars().count());
    let h = page.boxes[0];
    // x = 20 pt of 200, baseline 80 pt up a 100 pt page: near the top.
    assert!((h[0] - 0.1).abs() < 0.01, "{h:?}");
    assert!(h[1] > 0.05 && h[3] < 0.3, "{h:?}");
    let w = page.boxes[page.text.find('w').unwrap()];
    assert!(w[1] > h[3], "the second line is lower: {h:?} {w:?}");
    let e = page.boxes[1];
    assert!(e[0] >= h[2] - 0.001, "characters run left to right");
}

#[test]
fn page_text_boxes_follow_page_rotation() {
    let (_alone, document) = text_document(90);
    let page = document.text(0).unwrap();
    assert_eq!(page.text.trim_end(), "Hello\nworld");
    // Turned a quarter clockwise, the text runs top to bottom near the right edge.
    let (h, e) = (page.boxes[0], page.boxes[1]);
    assert!(h[0] > 0.5, "{h:?}");
    assert!(e[1] >= h[3] - 0.001, "{h:?} {e:?}");
}

#[test]
fn a_page_without_text_has_none() {
    let (_alone, document) = document(&[(72, 72, 0)]);
    let page = document.text(0).unwrap();
    assert!(page.text.trim().is_empty());
    assert!(document.text(1).is_err());
}

#[test]
fn a_page_beyond_the_document_is_an_error() {
    let (_alone, document) = document(&[(72, 72, 0)]);
    assert!(document.render(1, 128).is_err());
    assert!(document.render(CLOSE_DOCUMENT, 128).is_err());
}

#[test]
fn preview_modes_render_the_first_page_at_their_side() {
    let alone = alone();
    let path = alone.directory.path().join("modes.pdf");
    write_pdf(&path, &[(200, 100, 0), (50, 50, 0)]);
    for (mode, size) in [("pdf", (1024, 512)), ("pdf-grid", (128, 64))] {
        let Reply::Images { frames, .. } = decode(mode, &path) else {
            panic!("{mode} gave no image")
        };
        assert_eq!(frames[0].buffer().dimensions(), size);
    }
    assert!(matches!(decode("image", &path), Reply::Error { .. }));
}

#[test]
fn a_file_that_is_not_a_pdf_is_refused() {
    let alone = alone();
    let path = alone.directory.path().join("fake.pdf");
    std::fs::write(&path, b"%PDF-1.4\nnot really").unwrap();
    assert!(Document::open(&path).is_err());
    assert!(Document::open(&alone.directory.path().join("missing.pdf")).is_err());
}

#[test]
fn extreme_page_shapes_keep_at_least_one_pixel() {
    assert_eq!(fit_within(1.0, 100_000.0, 128).unwrap(), (1, 128));
    assert!(fit_within(0.0, 10.0, 128).is_err());
    assert!(fit_within(f64::NAN, 10.0, 128).is_err());
}

#[test]
fn bidi_marks_without_boxes_are_dropped() {
    let text = "\u{202B}أب\u{202C} ok\n".to_string();
    assert_eq!(without_bidi_marks(text.clone(), 6), "أب ok\n");
    assert_eq!(without_bidi_marks(text.clone(), 8), text);
}

#[test]
fn a_page_that_cannot_be_read_leaves_the_others() {
    let alone = alone();
    let path = alone.directory.path().join("damaged.pdf");
    write_pdf(&path, &[(72, 144, 0), (144, 72, 0), (100, 50, 0)]);
    let pages = |kids: &str| {
        let text = std::fs::read_to_string(&path).unwrap();
        let (start, end) = (
            text.find("/Kids [").unwrap() + 7,
            text.find("] /Count").unwrap(),
        );
        assert_eq!(kids.len(), end - start, "the offsets stay");
        std::fs::write(&path, format!("{}{kids}{}", &text[..start], &text[end..])).unwrap();
        Document::open(&path).unwrap()
    };
    // The second page is an object the file does not have. Poppler lists the third in its
    // place or not, by its version.
    let document = pages("3 0 R 9 0 R 7 0 R");
    let sizes = document.sizes().unwrap();
    let sizes: Vec<_> = sizes.lines().collect();
    assert_eq!((sizes.len(), sizes[0]), (3, "72 144"));
    assert!(sizes.contains(&"0 0"), "{sizes:?}");
    assert!(document.render(0, 128).is_ok());
    drop(document);
    assert!(pages("null  null  null ").sizes().is_err());
}
