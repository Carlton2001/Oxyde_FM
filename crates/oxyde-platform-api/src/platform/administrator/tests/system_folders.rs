use super::*;

#[test]
fn only_the_folders_a_computer_needs_are_kept_not_what_they_hold() {
    #[cfg(windows)]
    let (kept, free) = {
        let drive = std::env::var("SystemDrive").unwrap();
        let kept = [
            format!(r"{drive}\"),
            format!(r"{drive}\windows"),
            format!(r"{drive}\Windows\"),
            format!(r"\\?\{drive}\Program Files"),
            format!(r"{drive}\Program Files (x86)"),
            format!(r"{drive}\Users"),
            format!(r"{drive}\WINDOWS\system32"),
            format!(r"{drive}\Windows\SysWOW64"),
            format!(r"{drive}\Windows\WinSxS"),
            std::env::var("USERPROFILE").unwrap(),
        ];
        let free = [
            format!(r"{drive}\Windows\Temp"),
            format!(r"{drive}\Program Files\Oxyde"),
            format!(r"{drive}\Windows.old"),
            format!(r"{drive}\Windows\System32\drivers"),
            format!(r"{drive}\Users\Public"),
        ];
        (kept, free)
    };
    #[cfg(not(windows))]
    let home = std::env::var("HOME").unwrap();
    #[cfg(not(windows))]
    let (kept, free) = (
        [
            "/",
            "/usr",
            "/usr/",
            "/etc",
            "/home",
            "/var",
            "/boot",
            "/usr/bin",
            "/usr/lib64",
            "/var/lib",
            &home,
        ],
        [
            "/usr/local",
            "/etc/hosts",
            "/opt",
            "/srv",
            "/var/lib/dpkg",
            "/usr/share",
        ],
    );
    for path in kept {
        assert!(is_system_folder(Path::new(&path)), "{path}");
    }
    for path in free {
        assert!(!is_system_folder(Path::new(&path)), "{path}");
    }
}

/// A link to `/` or to the system volume, and another name of each folder through it.
#[test]
fn another_spelling_of_one_is_known_but_a_link_to_it_is_only_a_link() {
    let root = tempfile::tempdir().unwrap();
    let alias = root.path().join("alias");
    #[cfg(windows)]
    let (windows, folders) = {
        let windows = PathBuf::from(std::env::var("SystemRoot").unwrap());
        let link = |link: &Path, target: &Path| {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .args([link, target])
                .output();
            assert!(made.unwrap().status.success());
        };
        link(&alias, windows.parent().unwrap());
        link(&root.path().join("link"), &windows.join("System32"));
        (windows, ["Windows", r"Windows\System32", "Users"])
    };
    #[cfg(not(windows))]
    let folders = {
        std::os::unix::fs::symlink("/", &alias).unwrap();
        std::os::unix::fs::symlink("/usr/bin", root.path().join("link")).unwrap();
        ["usr/bin", "bin", "var/lib"]
    };
    #[cfg(windows)]
    assert!(windows.join("System32").exists());
    for folder in folders {
        let path = alias.join(folder);
        assert!(
            !is_system_folder(&path) && leads_to_system_folder(&path),
            "{folder}"
        );
    }
    let within = if cfg!(windows) {
        r"Windows\Temp"
    } else {
        "usr/share"
    };
    assert!(!leads_to_system_folder(&alias.join(within)));
    assert!(!leads_to_system_folder(&root.path().join("link")));
    assert!(!leads_to_system_folder(&alias));
}
