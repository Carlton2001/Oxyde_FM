//! Grid thumbnails and hover previews of PDFs: their first page through PDFium, in
//! the preview session or a one-shot worker, never in the parent.
use super::windows_pdfium::Document;
use crate::models::CommandError;
use image::RgbaImage;

const MAX_SIDE: u32 = crate::utils::image_preview_decode::POLICY.output_side;

pub(super) fn get(path: String) -> Result<RgbaImage, CommandError> {
    render(&path, MAX_SIDE)
}

pub(super) fn get_grid(path: String) -> Result<RgbaImage, CommandError> {
    render(&path, 128)
}

fn render(path: &str, max_side: u32) -> Result<RgbaImage, CommandError> {
    // The document and its file are released before returning.
    Document::open(&crate::utils::path_text::decode(path))?.render(0, max_side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_preview_native_pipeline_bounds_both_sides_and_preserves_bgra() {
        std::thread::spawn(|| {
            let directory = tempfile::tempdir().unwrap();
            for (width, height, rotation, expected) in [
                (72, 144, 0, (512, 1024)),
                (144, 72, 0, (1024, 512)),
                (72, 720, 0, (102, 1024)),
                (720, 72, 0, (1024, 102)),
                (72, 144, 90, (1024, 512)),
                (72, 72, 0, (1024, 1024)),
            ] {
                let path = directory
                    .path()
                    .join(format!("page-{width}-{height}-{rotation}.pdf"));
                super::super::windows_pdfium::write_pages(
                    &path,
                    &[(width, height, rotation, "1 0 0 rg 0 0 1000 1000 re f\n")],
                );
                let image = get(path.to_string_lossy().into_owned()).unwrap();
                assert_eq!(
                    image.dimensions(),
                    expected,
                    "page {width}x{height}, rotation {rotation}"
                );
                assert_eq!(
                    image.get_pixel(image.width() / 2, image.height() / 2).0,
                    [0, 0, 255, 255]
                );
                assert!(image.as_raw().len() <= 4 * 1024 * 1024);
                let grid = get_grid(path.to_string_lossy().into_owned()).unwrap();
                assert_eq!(grid.width().max(grid.height()), 128);
                // Rendering must release file/page resources before returning.
                std::fs::remove_file(path).unwrap();
            }
        })
        .join()
        .unwrap();
    }
}
