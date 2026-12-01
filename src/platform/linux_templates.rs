//! The templates folder Nautilus lists under New Document: `XDG_TEMPLATES_DIR`
//! of `user-dirs.dirs` (`~/Templates`, `~/Modèles`…). Its files are copied into
//! the folder shown; its subfolders become submenus. Under Plasma, KDE's own
//! `.desktop` templates follow, as in Dolphin's Create New.

use std::cmp::Ordering;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

mod desktop_entries;

/// As Nautilus: five levels of subfolders, thirty entries in each menu.
const MAX_LEVELS: usize = 5;
const MAX_ENTRIES: usize = 30;
/// Folders read at most for one list, so that a link to a large tree stays cheap.
const MAX_FOLDERS: usize = 64;

pub enum DocumentTemplate {
    /// `path` is copied as `name`.
    File {
        label: String,
        path: PathBuf,
        name: String,
    },
    /// A subfolder holding at least one template.
    Folder {
        label: String,
        entries: Vec<DocumentTemplate>,
    },
}

pub struct DocumentTemplates {
    /// The user's templates folder, when one is set; it may not exist yet.
    pub folder: Option<PathBuf>,
    pub entries: Vec<DocumentTemplate>,
    /// KDE's templates, read under Plasma only.
    pub desktop_entries: Vec<DocumentTemplate>,
}

/// The file list's name order: natural, case-insensitive.
fn compare_labels(left: &str, right: &str) -> Ordering {
    crate::utils::compare_natural(&left.to_lowercase(), &right.to_lowercase())
        .then_with(|| crate::utils::compare_natural(left, right))
}

/// Nautilus ignores a templates folder that is missing, the home folder or the root.
fn usable(directory: Option<PathBuf>, home: Option<&Path>) -> Option<PathBuf> {
    directory.filter(|directory| {
        directory.is_absolute() && directory != Path::new("/") && Some(directory.as_path()) != home
    })
}

pub(super) fn templates(show_hidden: bool) -> DocumentTemplates {
    let folder = usable(dirs::template_dir(), dirs::home_dir().as_deref());
    let entries = folder
        .as_deref()
        .map(|folder| list(folder, show_hidden))
        .unwrap_or_default();
    let desktop_entries =
        if desktop_entries::on_kde(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()) {
            let languages = desktop_entries::languages(|name| std::env::var(name).ok());
            desktop_entries::templates(&desktop_entries::data_dirs(), &languages)
        } else {
            Vec::new()
        };
    DocumentTemplates {
        folder,
        entries,
        desktop_entries,
    }
}

fn list(directory: &Path, show_hidden: bool) -> Vec<DocumentTemplate> {
    let mut budget = MAX_FOLDERS;
    list_folder(directory, show_hidden, 0, &mut budget)
}

fn list_folder(
    folder: &Path,
    show_hidden: bool,
    level: usize,
    budget: &mut usize,
) -> Vec<DocumentTemplate> {
    if *budget == 0 {
        return Vec::new();
    }
    *budget -= 1;
    let Ok(read) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let listed_hidden = super::linux_hidden_list::read(folder);
    let mut entries: Vec<(PathBuf, String, bool)> = read
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            // Links are followed, as GIO does for the templates.
            let is_dir = fs::metadata(&path).ok()?.is_dir();
            let label = entry.file_name().to_string_lossy().into_owned();
            let hidden =
                label.starts_with('.') || label.ends_with('~') || listed_hidden.contains(&label);
            // Hidden files are offered while hidden files are shown, hidden folders never
            // (a `.git` folder of templates).
            (!hidden || (show_hidden && !is_dir)).then_some((path, label, is_dir))
        })
        .collect();
    entries.sort_by(|left, right| {
        compare_labels(&left.1, &right.1).then_with(|| left.0.cmp(&right.0))
    });
    entries.truncate(MAX_ENTRIES);
    entries
        .into_iter()
        .filter_map(|(path, label, is_dir)| {
            if is_dir {
                if level + 1 > MAX_LEVELS {
                    return None;
                }
                let entries = list_folder(&path, show_hidden, level + 1, budget);
                (!entries.is_empty()).then_some(DocumentTemplate::Folder { label, entries })
            } else {
                let readable = fs::metadata(&path).is_ok_and(|metadata| metadata.is_file())
                    && rustix::fs::access(&path, rustix::fs::Access::READ_OK).is_ok();
                readable.then(|| DocumentTemplate::File {
                    name: label.clone(),
                    label,
                    path,
                })
            }
        })
        .collect()
}

/// Copies the template's contents into `folder` under the first free name. The copy
/// gets the default permissions and the current time, as in Nautilus; a failed copy
/// leaves no partial file.
pub(super) fn create(
    folder: &Path,
    template: &Path,
    names: &mut dyn Iterator<Item = String>,
) -> io::Result<PathBuf> {
    if !folder.is_absolute() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let mut source = crate::utils::open_regular::open_regular(template)?;
    for name in names {
        if name.is_empty() || name == "." || name == ".." || name.contains('/') {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let path = folder.join(name);
        let mut target = match open_new(&path) {
            Ok(target) => target,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        return match io::copy(&mut source, &mut target) {
            Ok(_) => Ok(path),
            Err(error) => {
                drop(target);
                let _ = fs::remove_file(&path);
                Err(error)
            }
        };
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists))
}

fn open_new(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o666)
        .open(path)
}

#[cfg(test)]
#[path = "linux_templates/tests/templates.rs"]
mod tests;
