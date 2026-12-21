//! Quick previewers already installed that open the file given as their argument,
//! offered for Space: found by their uninstall entry's folder, else at their usual
//! place. Store editions declare no command to start them with a path, so are left out.
use super::windows_registry::{open, string, subkey_names};
use std::path::PathBuf;
use windows::core::w;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

struct Known {
    /// The start of its uninstall entry's name.
    display_name: &'static str,
    /// The program, under its install folder.
    program: &'static str,
    /// Install folders by default: an environment variable and the folder under it.
    folders: &'static [(&'static str, &'static str)],
}

const KNOWN: [Known; 3] = [
    Known {
        display_name: "QuickLook",
        program: "QuickLook.exe",
        folders: &[
            ("LOCALAPPDATA", r"Programs\QuickLook"),
            ("ProgramFiles", "QuickLook"),
            ("ProgramFiles(x86)", "QuickLook"),
        ],
    },
    // Peek, PowerToys' previewer.
    Known {
        display_name: "PowerToys",
        program: r"WinUI3Apps\PowerToys.Peek.UI.exe",
        folders: &[("ProgramFiles", "PowerToys"), ("LOCALAPPDATA", "PowerToys")],
    },
    // Its uninstall entry carries the version: « Seer 4.9.0 ».
    Known {
        display_name: "Seer",
        program: "Seer.exe",
        folders: &[("ProgramFiles", "Seer"), ("ProgramFiles(x86)", "Seer")],
    },
];

pub(super) fn installed_viewer_applications() -> Vec<PathBuf> {
    let registered = install_locations();
    KNOWN
        .iter()
        .filter_map(|known| {
            let prefix = known.display_name.to_lowercase();
            registered
                .iter()
                .filter(|(name, _)| name.to_lowercase().starts_with(&prefix))
                .map(|(_, folder)| folder.clone())
                .chain(known.folders.iter().filter_map(|(variable, folder)| {
                    std::env::var_os(variable).map(|base| PathBuf::from(base).join(folder))
                }))
                .map(|folder| folder.join(known.program))
                .find(|program| program.is_file())
        })
        .collect()
}

/// Each uninstall entry's name and install folder, the user's and the machine's.
fn install_locations() -> Vec<(String, PathBuf)> {
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    const UNINSTALL_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut found = Vec::new();
    for (root, path) in [
        (HKEY_CURRENT_USER, UNINSTALL),
        (HKEY_LOCAL_MACHINE, UNINSTALL),
        (HKEY_LOCAL_MACHINE, UNINSTALL_32),
    ] {
        let Some(entries) = open(root, path) else {
            continue;
        };
        for name in subkey_names(entries.0) {
            let Some(entry) = open(entries.0, &name) else {
                continue;
            };
            let (Some(display_name), Some(folder)) = (
                string(entry.0, w!("DisplayName")),
                string(entry.0, w!("InstallLocation")),
            ) else {
                continue;
            };
            let folder = folder.trim().trim_matches('"');
            if !folder.is_empty() {
                found.push((display_name, PathBuf::from(folder)));
            }
        }
    }
    found
}
