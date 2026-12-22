use crate::models::{CommandError, DriveInfo, QuickAccessItem};

pub fn get_drives(skip_hardware_info: Option<bool>) -> Vec<DriveInfo> {
    crate::platform::platform()
        .volumes()
        .list(skip_hardware_info.unwrap_or(false))
}

pub fn get_quick_access_items() -> Result<Vec<QuickAccessItem>, CommandError> {
    Ok(crate::platform::platform().quick_access().items())
}

pub fn add_to_quick_access(path: String) -> Result<(), CommandError> {
    crate::platform::platform().quick_access().pin(&path)
}

pub fn remove_from_quick_access(path: String) -> Result<(), CommandError> {
    crate::platform::platform().quick_access().unpin(&path)
}

pub fn clear_app_cache() -> Result<(), CommandError> {
    #[cfg(target_os = "windows")]
    let _pause = crate::platform::platform().pause_icon_cache_writes();
    let _thumbnails = crate::platform::pause_thumbnail_writes();
    #[cfg(target_os = "windows")]
    crate::platform::platform().purge_icon_cache();
    if let Some(root) = crate::app_paths::cache_dir() {
        clear_generated_cache(&root)?;
    }
    Ok(())
}

/// Both folders are tried: one held open (a thumbnail being written) must not
/// leave the other in place while the interface has already dropped its images.
fn clear_generated_cache(root: &std::path::Path) -> Result<(), CommandError> {
    let mut first_error = None;
    for name in ["icons", "thumbnails"] {
        let path = root.join(name);
        match std::fs::remove_dir_all(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                first_error.get_or_insert(CommandError::IoError(format!(
                    "{}: {error}",
                    path.display()
                )));
            }
        }
    }
    first_error.map_or(Ok(()), Err)
}

/// Opens `path` in the application chosen for Space. False, launching nothing, when the
/// application or the item is not there, as for an archive's content: Oxyde's own
/// Viewer shows it instead.
pub async fn open_in_viewer_application(application: String, path: String) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || launch_viewer_application(&application, &path))
        .await
        .map_err(|error| error.to_string())?
}

/// Whether the application chosen for Space, as `path_text::encode` writes it, is still
/// there.
pub async fn viewer_application_exists(application: String) -> bool {
    tokio::task::spawn_blocking(move || application_exists(&application))
        .await
        .unwrap_or(false)
}

fn application_exists(application: &str) -> bool {
    crate::utils::path_text::decode(application).is_file()
}

fn launch_viewer_application(application: &str, path: &str) -> Result<bool, String> {
    let path = crate::utils::path_text::decode(path);
    if !application_exists(application) || !path.exists() {
        return Ok(false);
    }
    let application = crate::utils::path_text::decode(application);
    crate::platform::platform()
        .launch_viewer_application(&application, &path)
        .map(|()| true)
        .map_err(|error| format!("{}: {error}", application.display()))
}

/// Quick previewers installed that Space could open items in, as `path_text::encode`
/// writes them.
pub async fn installed_viewer_applications() -> Vec<String> {
    tokio::task::spawn_blocking(|| {
        crate::platform::platform()
            .installed_viewer_applications()
            .iter()
            .map(|path| crate::utils::path_text::encode(path))
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// The application a path typed for Space names, as `path_text::encode` writes it: the
/// text without its surrounding spaces or quotes, as Windows' "Copy as path" puts them.
/// None when it names no file.
pub async fn typed_viewer_application(text: String) -> Option<String> {
    tokio::task::spawn_blocking(move || typed_application(&text))
        .await
        .ok()
        .flatten()
}

fn typed_application(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .unwrap_or(text)
        .trim();
    if text.is_empty() {
        return None;
    }
    let path = std::path::PathBuf::from(if cfg!(windows) {
        text.replace('/', "\\")
    } else {
        text.to_owned()
    });
    path.is_file()
        .then(|| crate::utils::path_text::encode(&path))
}

#[cfg(test)]
#[path = "system/tests/viewer_application.rs"]
mod viewer_application_tests;

#[cfg(test)]
mod cache_tests {
    use super::clear_generated_cache;

    #[test]
    fn cleanup_preserves_configuration_and_unrelated_data() {
        let root = tempfile::tempdir().unwrap();
        for name in ["icons", "thumbnails", "other-data"] {
            let directory = root.path().join(name);
            std::fs::create_dir(&directory).unwrap();
            std::fs::write(directory.join("asset"), b"data").unwrap();
        }
        std::fs::write(root.path().join("config.json"), b"preferences").unwrap();
        clear_generated_cache(root.path()).unwrap();
        assert!(!root.path().join("icons").exists());
        assert!(!root.path().join("thumbnails").exists());
        assert!(root.path().join("other-data/asset").exists());
        assert_eq!(
            std::fs::read(root.path().join("config.json")).unwrap(),
            b"preferences"
        );
        clear_generated_cache(root.path()).unwrap();
    }

    #[test]
    fn cleanup_reports_failure_for_an_invalid_cache_directory() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("icons"), b"invalid directory").unwrap();
        assert!(clear_generated_cache(root.path()).is_err());
    }
}
