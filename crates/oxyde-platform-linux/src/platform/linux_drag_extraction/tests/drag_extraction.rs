//! On a private session bus: `dbus-run-session` runs the test.
use super::*;
use std::time::Duration;

#[test]
#[ignore = "needs a session bus of its own"]
fn a_receiver_asks_the_source_to_write_into_its_folder() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let extraction = serve(Box::new(move |folder| sender.send(folder).unwrap()));
    let [service, object] = DRAG_EXTRACTION_TYPES;
    let ask = |kind: &str| {
        (0..100).find_map(|_| {
            let answer = extraction(kind);
            if answer.is_none() {
                std::thread::sleep(Duration::from_millis(20));
            }
            answer
        })
    };
    let name = String::from_utf8(ask(service).unwrap()).unwrap();
    let path = String::from_utf8(ask(object).unwrap()).unwrap();
    assert!(extraction("text/plain").is_none());
    zbus::blocking::Connection::session()
        .unwrap()
        .call_method(
            Some(name.as_str()),
            path.as_str(),
            Some("org.kde.ark.DndExtract"),
            "extractSelectedFilesTo",
            &("/home/user/Dossier é",),
        )
        .unwrap();
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(5)).unwrap(),
        "/home/user/Dossier é"
    );
}
