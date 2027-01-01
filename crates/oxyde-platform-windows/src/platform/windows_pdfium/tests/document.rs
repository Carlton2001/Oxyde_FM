use super::*;

/// A PDF whose pages each have a size, a rotation and a content stream in Helvetica.
pub(in crate::platform) fn write_pages(path: &Path, pages: &[(u32, u32, u32, &str)]) {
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
    for (index, (width, height, rotation, content)) in pages.iter().enumerate() {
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

const RED: &str = "1 0 0 rg 0 0 1000 1000 re f\n";

#[test]
fn pages_are_measured_after_rotation_and_rendered_red_in_bgra() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("pages.pdf");
    write_pages(&path, &[(72, 144, 0, RED), (72, 144, 90, RED)]);
    let document = Document::open(&path).unwrap();
    assert_eq!(document.sizes().unwrap(), "72 144\n144 72\n");
    let upright = document.render(0, 1024).unwrap();
    assert_eq!(upright.dimensions(), (512, 1024));
    assert_eq!(upright.get_pixel(256, 512).0, [0, 0, 255, 255]);
    assert_eq!(document.render(1, 1024).unwrap().dimensions(), (1024, 512));
    assert!(document.render(2, 1024).is_err());
    drop(document);
    std::fs::remove_file(&path).expect("A closed document must release its file");
}

#[test]
fn a_page_that_cannot_be_read_leaves_the_others_readable() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("damaged.pdf");
    write_pages(&path, &[(72, 144, 0, RED); 3]);
    // The second page becomes a null object, of the same length to keep the offsets.
    let mut pdf = std::fs::read(&path).unwrap();
    let find = |pdf: &[u8], from: usize, text: &[u8]| {
        from + pdf[from..]
            .windows(text.len())
            .position(|part| part == text)
            .unwrap()
    };
    let start = find(&pdf, 0, b"\n5 0 obj\n") + b"\n5 0 obj\n".len();
    let end = find(&pdf, start, b"\nendobj");
    pdf[start..end].fill(b' ');
    pdf[start..start + 4].copy_from_slice(b"null");
    std::fs::write(&path, pdf).unwrap();
    let document = Document::open(&path).unwrap();
    assert_eq!(document.sizes().unwrap(), "72 144\n0 0\n72 144\n");
    assert!(document.render(0, 128).is_ok());
    assert!(document.render(1, 128).is_err());
    assert!(document.render(2, 128).is_ok());
}

/// The bounds of the page's dark pixels, as fractions of the rendered page.
fn ink(image: &image::RgbaImage) -> [f32; 4] {
    let (width, height) = image.dimensions();
    let mut bounds = [1.0f32, 1.0, 0.0, 0.0];
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel.0[0] < 128 {
            let (x, y) = (x as f32 / width as f32, y as f32 / height as f32);
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x),
                bounds[3].max(y),
            ];
        }
    }
    bounds
}

#[test]
fn text_boxes_cover_the_drawn_text_on_upright_and_turned_pages() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("text.pdf");
    let content = "BT /F1 20 Tf 20 150 Td (Hi you) Tj 0 -40 Td (next) Tj ET\n";
    let pages: Vec<_> = [0, 90, 180, 270]
        .map(|rotation| (300, 200, rotation, content))
        .into();
    write_pages(&path, &pages);
    let document = Document::open(&path).unwrap();
    for (index, (_, _, rotation, _)) in pages.iter().enumerate() {
        let page = document.text(index as u32).unwrap();
        // PDFium may read a turned page's lines in the order they show.
        let mut lines: Vec<_> = page.text.lines().filter(|line| !line.is_empty()).collect();
        lines.sort();
        assert_eq!(lines, ["Hi you", "next"], "rotation {rotation}");
        assert_eq!(page.boxes.len(), page.text.chars().count());
        let text = page.boxes.iter().fold([1.0f32, 1.0, 0.0, 0.0], |a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        });
        let ink = ink(&document.render(index as u32, 1024).unwrap());
        // Loose boxes span the font's whole height: they hold the ink, a little wider.
        for side in 0..2 {
            assert!(
                text[side] <= ink[side] + 0.01,
                "rotation {rotation}: {text:?} {ink:?}"
            );
            assert!(
                text[side + 2] >= ink[side + 2] - 0.01,
                "rotation {rotation}: {text:?} {ink:?}"
            );
            assert!(
                ink[side] - text[side] < 0.1,
                "rotation {rotation}: {text:?} {ink:?}"
            );
            assert!(
                text[side + 2] - ink[side + 2] < 0.1,
                "rotation {rotation}: {text:?} {ink:?}"
            );
        }
    }
    let upright = document.text(0).unwrap();
    assert_eq!(upright.text.trim_end(), "Hi you\nnext");
    let first_line = upright.boxes[0];
    let second_line = upright.boxes[upright.text.find('n').unwrap()];
    assert!(
        second_line[1] > first_line[3],
        "the second line is below the first"
    );
    assert!(document.text(4).is_err());
}

#[test]
fn damaged_files_are_refused_with_a_reason() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("broken.pdf");
    std::fs::write(&path, b"not a pdf").unwrap();
    let error = Document::open(&path).err().unwrap();
    assert!(error.to_string().contains("damaged"), "{error}");
}
