use super::without_own;
use crate::i18n::Message;
use oxyde_platform_api::models::WinMenuItem;

fn left(verbs: &[Option<&str>], offers: impl Fn(Message) -> bool) -> Vec<Option<String>> {
    let entries = verbs.iter().map(|verb| WinMenuItem {
        verb: verb.map(str::to_owned),
        ..Default::default()
    });
    let left = without_own(entries.collect(), offers);
    left.into_iter().map(|entry| entry.verb).collect()
}

#[test]
fn a_command_goes_only_where_oxyde_offers_it() {
    let drive = [Some("Format"), Some("eject"), Some("encrypt-bde"), None];
    let kept = [Some("encrypt-bde".to_owned()), None];
    let usb = |message| matches!(message, Message::FormatDrive | Message::EjectDrive);
    assert_eq!(left(&drive, usb), kept);
    // A CD drive, which Oxyde neither formats nor ejects.
    assert_eq!(left(&drive, |_| false).len(), drive.len());
}

#[test]
fn ejecting_the_drive_of_a_disk_image_is_unmounting_it() {
    let image = |message| matches!(message, Message::UnmountDiskImage);
    assert!(left(&[Some("eject"), Some("mount")], image).is_empty());
}
