//! With a real keyring, of a private session bus: `dbus-run-session` runs the test, once
//! `gnome-keyring-daemon --unlock` has read a password there.
use super::*;

const VOLUME: &str = "0f1e2d3c-oxyde-test";

fn kept() -> Option<String> {
    lookup(VOLUME).unwrap().map(|password| password.to_string())
}

#[test]
#[ignore = "needs a session bus of its own with an unlocked keyring"]
fn a_password_is_kept_replaced_and_forgotten() {
    assert_eq!(kept(), None);
    save(VOLUME, "first é", PasswordSave::Session, "Test").unwrap();
    assert_eq!(kept().as_deref(), Some("first é"));
    // In another collection: the one of the session gives way.
    save(VOLUME, "second", PasswordSave::Permanently, "Test").unwrap();
    assert_eq!(kept().as_deref(), Some("second"));
    save(VOLUME, "third", PasswordSave::Permanently, "Test").unwrap();
    assert_eq!(kept().as_deref(), Some("third"));
    let found = |attribute: &str| {
        let output = std::process::Command::new("secret-tool")
            .args(["lookup", "gvfs-luks-uuid", attribute])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    // As libsecret, which GVfs calls, finds it.
    assert_eq!(found(VOLUME), "third");
    save(VOLUME, "", PasswordSave::Never, "").unwrap();
    assert_eq!(kept(), None);
    assert_eq!(found(VOLUME), "");
}
