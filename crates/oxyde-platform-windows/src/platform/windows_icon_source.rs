//! Stable Shell requests shared by the UI asset cache and native icon caches.

const UNIQUE_EXTENSIONS: &[&str] = &[
    "exe",
    "ico",
    "cur",
    "ani",
    "lnk",
    "url",
    "cpl",
    "msi",
    "msix",
    "appx",
    "bat",
    "cmd",
    "msc",
    "ps1",
    "scr",
    "theme",
    "themepack",
];

pub(super) fn source(path: &str, is_dir: bool, preserve_path: bool) -> String {
    let path = path.replace('/', "\\");
    if preserve_path || path.starts_with("oxyde_ext_") || path == "oxyde_file_generic" {
        return path;
    }
    if is_dir {
        return if special_directory(&path) {
            path
        } else {
            "oxyde_dir_generic".into()
        };
    }
    match extension(&path).as_deref() {
        Some(ext) if UNIQUE_EXTENSIONS.contains(&ext) => path,
        Some(ext) if !ext.is_empty() => format!("oxyde_ext_{ext}"),
        _ => "oxyde_file_generic".into(),
    }
}

fn extension(path: &str) -> Option<String> {
    let name = path.rsplit('\\').next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
}

/// A file whose icon is its own (an .exe, .lnk or .ico), not its type's.
pub(super) fn has_own_icon(path: &str) -> bool {
    extension(path).is_some_and(|ext| UNIQUE_EXTENSIONS.contains(&ext.as_str()))
}

fn special_directory(path: &str) -> bool {
    let path = path.trim_end_matches('\\');
    if path.ends_with(':') || path.starts_with("::{") || path.starts_with('?') {
        return true;
    }
    // Asking the Shell for a distribution's icon would start it.
    if path.starts_with("\\\\") && path[2..].split('\\').count() <= 2 && !super::is_wsl_path(path) {
        return true;
    }
    let lower = path.to_lowercase();
    let parts: Vec<_> = lower.split('\\').collect();
    if let Some(index) = parts.iter().position(|part| *part == "users") {
        if parts.len() == index + 3 {
            return matches!(
                parts[index + 2],
                "documents"
                    | "downloads"
                    | "desktop"
                    | "pictures"
                    | "videos"
                    | "music"
                    | "favorites"
                    | "links"
                    | "onedrive"
                    | "searches"
                    | "contacts"
                    | "3d objects"
                    | "mes documents"
                    | "mes images"
                    | "mes vidéos"
                    | "téléchargements"
                    | "bureau"
                    | "ma musique"
            );
        }
    }
    false
}

#[cfg(test)]
#[path = "windows_icon_source/tests/source.rs"]
mod tests;
