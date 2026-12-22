use super::super::super::PdfSession;
use super::super::tests::write_pdf;
use super::*;

/// The application binary, which serves as its own worker.
fn oxyde() -> PathBuf {
    let executable = crate::platform::built_binary::path("oxyde");
    assert!(
        executable.is_file(),
        "Build oxyde before worker tests: cargo build --offline --workspace --bins"
    );
    executable
}

#[test]
fn session_keeps_the_document_open_across_page_requests() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("two.pdf");
    write_pdf(&path, &[(72, 144, 0), (144, 72, 0)]);

    let mut session = Session::open_in(&oxyde(), &path).unwrap();
    assert_eq!(session.sizes(), [(72.0, 144.0), (144.0, 72.0)]);
    // The document stays open even once its file is gone.
    std::fs::remove_file(&path).unwrap();
    let last = session.page(1).unwrap();
    assert!(last.width() > last.height());
    assert!(session.page(2).is_err());
    assert!(
        session.page(0).is_ok(),
        "A page error must not close the session"
    );
    session.close().unwrap();
    assert!(session.page(0).is_err());
}

#[test]
fn session_answers_text_and_page_requests_in_turn() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("text.pdf");
    let content = "BT /F1 10 Tf 20 80 Td (Hello) Tj ET\n".to_string();
    super::super::tests::write_pages(&path, &[(200, 100, 0)], &[content]);

    let mut session = Session::open_in(&oxyde(), &path).unwrap();
    assert!(session.has_text());
    let page = session.text(0).unwrap();
    assert_eq!(page.text.trim_end(), "Hello");
    assert_eq!(page.boxes.len(), page.text.chars().count());
    assert!(session.page(0).is_ok());
    assert!(session.text(1).is_err());
    assert!(
        session.text(0).is_ok(),
        "A page error must not close the session"
    );
    assert!(session.text(TEXT_REQUEST).is_err());
    session.close().unwrap();
}

#[test]
fn a_failed_request_starts_a_new_worker_a_few_times_but_not_once_closed() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("two.pdf");
    write_pdf(&path, &[(72, 144, 0), (144, 72, 0)]);

    let mut session = Session::open_in(&oxyde(), &path).unwrap();
    for _ in 0..MAX_RESTARTS {
        // As a request that timed out or crashed the worker leaves it.
        session.worker = None;
        assert!(session.text(0).is_ok());
        assert!(session.page(1).is_ok());
    }
    session.worker = None;
    assert!(session.page(0).is_err(), "Restarts are bounded");

    let mut session = Session::open_in(&oxyde(), &path).unwrap();
    session.close().unwrap();
    assert!(session.page(0).is_err());
    assert!(session.text(0).is_err());
}

#[test]
fn a_document_with_other_pages_is_not_reopened() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("changed.pdf");
    write_pdf(&path, &[(72, 144, 0), (144, 72, 0)]);

    let mut session = Session::open_in(&oxyde(), &path).unwrap();
    session.worker = None;
    write_pdf(&path, &[(72, 72, 0)]);
    assert!(session.page(0).is_err());
    write_pdf(&path, &[(72, 144, 0), (144, 72, 0)]);
    assert!(session.page(0).is_err(), "A changed document stays closed");
}

#[test]
fn thumbnails_come_back_at_their_side() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("wide.pdf");
    write_pdf(&path, &[(200, 100, 0)]);
    assert_eq!(
        thumbnail_in(&oxyde(), &path, true).unwrap().dimensions(),
        (128, 64)
    );
    assert_eq!(
        thumbnail_in(&oxyde(), &path, false).unwrap().dimensions(),
        (1024, 512)
    );
}

#[test]
fn a_damaged_document_is_an_error_from_the_worker() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("damaged.pdf");
    std::fs::write(&path, b"%PDF-1.7\n1 0 obj << /Type /Catalog").unwrap();
    assert!(thumbnail_in(&oxyde(), &path, true).is_err());
    assert!(Session::open_in(&oxyde(), &path).is_err());
}
