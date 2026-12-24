use super::*;

fn managed(path: &str) -> bool {
    is_managed(Path::new(path), Some(Path::new("/home/ann")))
}

#[test]
fn system_and_application_folders_are_managed() {
    for path in [
        "/usr",
        "/opt",
        "/proc",
        "/var/lib",
        "/home/ann/.cache",
        "/home/ann/.local",
        "/home/ann/snap",
    ] {
        assert!(managed(path), "{path}");
    }
}

#[test]
fn the_users_folders_are_not_managed() {
    for path in [
        "/",
        "/home",
        "/home/ann",
        "/home/ann/Documents",
        "/var",
        "/var/home",
        "/mnt/backup/usr",
        "/home/ann/backup/.cache",
        "/usr/share",
    ] {
        assert!(!managed(path), "{path}");
    }
}
