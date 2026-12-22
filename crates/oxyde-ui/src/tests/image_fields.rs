use oxyde_preview::utils::file_metadata::FileMetadata;
use std::{path::Path, time::Instant};

#[test]
fn one_session_reads_the_fields_of_many_files() {
    let directory = tempfile::tempdir().unwrap();
    let photo = directory.path().join("photo.jpg");
    image::RgbImage::new(73, 45).save(&photo).unwrap();
    let text = directory.path().join("text.jpg");
    std::fs::write(&text, b"not a photo").unwrap();
    let executable = crate::platform::built_binary::path("oxyde-image-worker");
    let started = Instant::now();
    crate::platform::fixtures::with_fields_session(&executable, |request| {
        let mut read =
            |path: &Path| -> FileMetadata { serde_json::from_slice(&request(path)).unwrap() };
        assert_eq!(read(&photo).get("dimensions"), Some("73x45"));
        let cold = started.elapsed();
        let warm = Instant::now();
        for _ in 0..100 {
            assert_eq!(read(&photo).get("dimensions"), Some("73x45"));
        }
        println!("first {cold:?}, then {:?} per file", warm.elapsed() / 100);
        // An unknown content is an answer, not a failure that would restart the process.
        assert!(!read(&text).known);
    });
}
