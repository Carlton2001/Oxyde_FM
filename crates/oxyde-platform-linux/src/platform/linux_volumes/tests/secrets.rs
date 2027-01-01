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

/// A keyring without a collection for the session, as KeePassXC's: whether one was created.
struct WithoutSession(std::sync::Arc<std::sync::atomic::AtomicBool>);

/// The password it kept for good: whether it was deleted.
struct Kept(std::sync::Arc<std::sync::atomic::AtomicBool>);

#[zbus::interface(name = "org.freedesktop.Secret.Item")]
impl Kept {
    fn delete(&self) -> OwnedObjectPath {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
        ObjectPath::from_static_str_unchecked("/").into()
    }
}

#[zbus::interface(name = "org.freedesktop.Secret.Service")]
impl WithoutSession {
    fn open_session(&self, _algorithm: &str, _input: Value<'_>) -> (OwnedValue, OwnedObjectPath) {
        let path = ObjectPath::from_static_str_unchecked("/session");
        (Value::from("").try_into().unwrap(), path.into())
    }

    fn search_items(
        &self,
        _attributes: HashMap<String, String>,
    ) -> (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) {
        let kept = ObjectPath::from_static_str_unchecked("/kept");
        (vec![kept.into()], Vec::new())
    }

    fn read_alias(&self, _name: &str) -> OwnedObjectPath {
        ObjectPath::from_static_str_unchecked("/").into()
    }

    fn create_collection(
        &self,
        _properties: HashMap<String, OwnedValue>,
        _alias: &str,
    ) -> (OwnedObjectPath, OwnedObjectPath) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
        let none = || ObjectPath::from_static_str_unchecked("/").into();
        (none(), none())
    }
}

#[test]
#[ignore = "needs a session bus of its own, without a keyring"]
fn a_password_for_the_session_never_outlives_it_and_ends_the_one_kept_for_good() {
    let created = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let deleted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let _service = zbus::blocking::connection::Builder::session()
        .unwrap()
        .name(SERVICE)
        .unwrap()
        .serve_at(PATH, WithoutSession(created.clone()))
        .unwrap()
        .serve_at("/kept", Kept(deleted.clone()))
        .unwrap()
        .build()
        .unwrap();
    save(VOLUME, "secret", PasswordSave::Session, "Test").unwrap_err();
    assert!(!created.load(std::sync::atomic::Ordering::Relaxed));
    assert!(deleted.load(std::sync::atomic::Ordering::Relaxed));
}
