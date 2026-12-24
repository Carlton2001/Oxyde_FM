use super::*;

fn managed(path: &str) -> bool {
    is_managed(Path::new(path), Some(Path::new(r"C:\Users")))
}

#[test]
fn system_and_application_folders_are_managed_at_the_root_of_any_drive() {
    for path in [
        r"C:\Windows",
        r"c:\PROGRAM FILES",
        r"D:\Program Files (x86)",
        r"E:\WindowsApps",
        r"C:\Users\ann\AppData",
        r"c:\users\Ann\appdata",
        r"\\wsl.localhost\Ubuntu\usr",
        r"\\wsl$\Ubuntu\var",
    ] {
        assert!(managed(path), "{path}");
    }
}

#[test]
fn folders_of_the_same_name_elsewhere_are_the_users() {
    for path in [
        r"C:\",
        r"C:\Users",
        r"C:\Users\ann",
        r"C:\Users\ann\Documents",
        r"D:\Backup\Windows",
        r"D:\Backup\Program Files",
        r"D:\Backup\ann\AppData",
        // Only the folder itself: a search asked for below it goes on.
        r"C:\Windows\Fonts",
        r"\\wsl.localhost\Ubuntu",
        r"\\wsl.localhost\Ubuntu\home",
        r"\\wsl.localhost\Ubuntu\home\usr",
    ] {
        assert!(!managed(path), "{path}");
    }
}
