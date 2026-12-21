use super::*;

fn resolve(root: &Path) -> io::Result<StoragePaths> {
    StoragePaths::resolve(
        &root.join("Oxyde_FM.exe"),
        Some(root.join("profile/config")),
        Some(root.join("profile/cache")),
        root.join("system-temp"),
    )
}

#[test]
fn absent_data_directory_preserves_installed_paths() {
    let root = tempfile::tempdir().unwrap();
    let paths = resolve(root.path()).unwrap();
    assert!(!paths.portable);
    assert_eq!(
        paths.config.unwrap(),
        root.path().join("profile/config/Oxyde")
    );
    assert_eq!(
        paths.cache.unwrap(),
        root.path().join("profile/cache/Oxyde")
    );
    assert_eq!(paths.temporary, root.path().join("system-temp"));
}

#[test]
fn portable_paths_and_temporary_files_stay_beside_executable() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("data")).unwrap();
    // Resolved like the data folder: Windows may give the temporary folder as a short 8.3 name.
    let data = real_path(&root.path().join("data"));
    let paths = resolve(root.path()).unwrap();
    paths.prepare().unwrap();
    assert!(paths.portable);
    assert_eq!(paths.config.unwrap(), data);
    assert_eq!(paths.cache.unwrap(), data.join("cache"));
    assert_eq!(paths.temporary, data.join("temp"));
    assert_eq!(paths.system_temporary, root.path().join("system-temp"));
    assert!(data.join("temp").is_dir());
    assert!(!root.path().join("profile").exists());
    assert_eq!(std::fs::read_dir(&data).unwrap().count(), 1);
}

#[test]
fn a_data_file_is_an_error_instead_of_a_profile_fallback() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("data"), b"invalid marker").unwrap();
    assert!(resolve(root.path()).is_err());
    assert!(!root.path().join("profile").exists());
}

#[test]
fn portable_storage_never_uses_existing_user_preferences() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile/config/Oxyde");
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(profile.join("config.json"), b"existing preferences").unwrap();
    std::fs::create_dir(root.path().join("data")).unwrap();
    let paths = resolve(root.path()).unwrap();
    assert!(!paths.config.unwrap().join("config.json").exists());
    assert_eq!(
        std::fs::read(profile.join("config.json")).unwrap(),
        b"existing preferences"
    );
}

#[test]
fn unavailable_portable_temp_does_not_fall_back_to_system_temp() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("data")).unwrap();
    std::fs::write(root.path().join("data/temp"), b"blocked").unwrap();
    assert!(resolve(root.path()).unwrap().prepare().is_err());
    assert!(!root.path().join("system-temp").exists());
}

#[cfg(windows)]
#[test]
fn junctions_in_application_roots_resolve_to_plain_paths() {
    let root = tempfile::tempdir().unwrap();
    let real = root.path().join("real");
    std::fs::create_dir(&real).unwrap();
    let link = root.path().join("link");
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&real)
        .output()
        .unwrap();
    assert!(status.status.success());
    let resolved = real_path(&link);
    assert!(!resolved.to_string_lossy().starts_with(r"\\?\"));
    assert_eq!(
        std::fs::canonicalize(&resolved).unwrap(),
        std::fs::canonicalize(&real).unwrap()
    );
    assert_eq!(resolved.file_name(), real.file_name());
    // A missing root stays as given.
    assert_eq!(
        real_path(&root.path().join("missing")),
        root.path().join("missing")
    );
}

#[cfg(windows)]
#[test]
fn verbatim_prefixes_stay_where_the_plain_form_names_another_file() {
    assert_eq!(
        without_verbatim_prefix(PathBuf::from(r"\\?\C:\folder\name.")),
        PathBuf::from(r"\\?\C:\folder\name.")
    );
    assert_eq!(
        without_verbatim_prefix(PathBuf::from(r"\\?\C:\folder\name")),
        PathBuf::from(r"C:\folder\name")
    );
    assert_eq!(
        without_verbatim_prefix(PathBuf::from(r"\\?\UNC\server\share")),
        PathBuf::from(r"\\?\UNC\server\share")
    );
}

#[cfg(unix)]
#[test]
fn linked_data_uses_its_resolved_root() {
    let root = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(data.path(), root.path().join("data")).unwrap();
    let paths = resolve(root.path()).unwrap();
    paths.prepare().unwrap();
    assert_eq!(paths.config.unwrap(), real_path(data.path()));
    assert_eq!(paths.temporary, real_path(data.path()).join("temp"));
    assert!(!root.path().join("profile").exists());
}

#[test]
fn missing_portable_link_target_never_selects_installed_storage() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("persist");
    let link = root.path().join("data");
    std::fs::create_dir(&target).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()
        .unwrap()
        .status
        .success());
    assert_eq!(
        resolve(root.path()).unwrap().config.unwrap(),
        real_path(&target)
    );
    std::fs::remove_dir(&target).unwrap();
    assert!(resolve(root.path()).is_err());
    assert!(!root.path().join("profile").exists());
}

#[test]
fn unwritable_portable_root_refuses_startup_without_fallback() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let paths = resolve(root.path()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o500)).unwrap();
    }
    #[cfg(windows)]
    {
        // Deny file creation to Everyone on the disposable directory alone.
        assert!(std::process::Command::new("icacls")
            .arg(&data)
            .args(["/deny", "*S-1-1-0:(WD)"])
            .output()
            .unwrap()
            .status
            .success());
    }
    let result = paths.prepare();
    #[cfg(unix)]
    std::fs::set_permissions(&data, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert!(!data.join("temp").exists());
    assert!(!root.path().join("profile").exists());
    assert!(!root.path().join("system-temp").exists());
}
