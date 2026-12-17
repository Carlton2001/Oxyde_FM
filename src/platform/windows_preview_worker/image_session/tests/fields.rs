use super::*;
use crate::utils::file_metadata::FileMetadata;
use windows::Win32::System::Threading::GetProcessId;

#[test]
fn one_session_reads_the_fields_of_many_files() {
    let directory = tempfile::tempdir().unwrap();
    let photo = directory.path().join("photo.jpg");
    image::RgbImage::new(73, 45).save(&photo).unwrap();
    let text = directory.path().join("text.jpg");
    std::fs::write(&text, b"not a photo").unwrap();
    let executable = crate::platform::built_binary::path("oxyde-image-worker.exe");
    let started = Instant::now();
    let mut session = Session::start_with(&executable, started, FIELDS).unwrap();
    let process = HANDLE(session.worker.child.as_raw_handle());
    let pid = unsafe { GetProcessId(process) };
    let mut read = |path: &Path| -> FileMetadata {
        let file = std::fs::File::open(path).unwrap();
        let reply = session.request(&file, FIELDS_KIND, Instant::now(), DEADLINE);
        serde_json::from_slice(&fields_reply(&reply.unwrap()).unwrap()).unwrap()
    };
    assert_eq!(read(&photo).get("dimensions"), Some("73x45"));
    let cold = started.elapsed();
    let warm = Instant::now();
    for _ in 0..100 {
        assert_eq!(read(&photo).get("dimensions"), Some("73x45"));
    }
    println!("first {cold:?}, then {:?} per file", warm.elapsed() / 100);
    // An unknown content is an answer, not a failure that would restart the process.
    assert!(!read(&text).known);
    assert_eq!(unsafe { GetProcessId(process) }, pid);
    assert!(session.reusable());
}
