//! Applications for « Open With », from GIO's desktop entries and `mimeapps.list`, as
//! Nautilus's application chooser reads and writes them.
use super::library::{gio, GList, Gio, Object};
use super::{borrowed, failure, taken, text, Owned};
use crate::models::{ApplicationChoice, ApplicationFit, ApplicationIcon};
use crate::utils::path_text;
use std::collections::HashSet;
use std::ffi::CString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

/// The file types of `paths`, without repeats, in their order.
fn content_types(paths: &[String]) -> Vec<String> {
    let mut types: Vec<String> = Vec::new();
    for path in paths {
        let path = path_text::decode(path);
        let name = crate::platform::linux_mime::type_name(&path, path.is_dir());
        if !types.iter().any(|known| known == name) {
            types.push(name.to_owned());
        }
    }
    types
}

/// Takes a list of applications, each with the reference it holds.
unsafe fn applications(gio: &'static Gio, list: *mut GList) -> Vec<Owned> {
    let mut found = Vec::new();
    let mut cell = list;
    while !cell.is_null() {
        // SAFETY: a list GIO returned, each cell holding one reference now owned here.
        unsafe {
            found.extend(Owned::new(gio, (*cell).data));
            cell = (*cell).next;
        }
    }
    // SAFETY: the cells alone; their references were taken above.
    unsafe { (gio.g_list_free)(list) };
    found
}

fn id_of(gio: &Gio, application: Object) -> String {
    // SAFETY: a live application; the identifier belongs to it.
    unsafe { borrowed((gio.g_app_info_get_id)(application)) }
}

/// Identifiers of the applications GIO lists for each type, kept when every type lists them.
fn common(
    gio: &'static Gio,
    types: &[String],
    list: unsafe extern "C" fn(*const std::ffi::c_char) -> *mut GList,
) -> Vec<(String, Owned)> {
    let mut shared: Option<Vec<(String, Owned)>> = None;
    for content_type in types {
        let name = text(content_type);
        // SAFETY: a type name; the list is taken whole.
        let found = unsafe { applications(gio, list(name.as_ptr())) };
        let found: Vec<_> = found
            .into_iter()
            .map(|app| (id_of(gio, app.1), app))
            .filter(|(id, _)| !id.is_empty())
            .collect();
        shared = Some(match shared {
            None => found,
            Some(kept) => {
                let ids: HashSet<_> = found.iter().map(|(id, _)| id.clone()).collect();
                kept.into_iter()
                    .filter(|(id, _)| ids.contains(id))
                    .collect()
            }
        });
    }
    shared.unwrap_or_default()
}

/// The application opening every type by default, when they share one.
fn shared_default(gio: &'static Gio, types: &[String]) -> Option<String> {
    let mut default = None;
    for content_type in types {
        let name = text(content_type);
        // SAFETY: a type name; the application returned is owned.
        let app = Owned::new(gio, unsafe {
            (gio.g_app_info_get_default_for_type)(name.as_ptr(), 0)
        })?;
        let id = id_of(gio, app.1);
        if default.get_or_insert_with(|| id.clone()) != &id {
            return None;
        }
    }
    default
}

fn shown(gio: &Gio, application: Object) -> bool {
    // SAFETY: a live application.
    unsafe { (gio.g_app_info_should_show)(application) != 0 }
}

/// Recommended, then related, then every other application, as GNOME sorts them.
pub(in crate::platform) fn choices(paths: &[String]) -> Result<Vec<ApplicationChoice>, String> {
    let gio = gio().ok_or("GIO is unavailable")?;
    let types = content_types(paths);
    if types.is_empty() {
        return Ok(Vec::new());
    }
    let default = shared_default(gio, &types);
    let recommended = common(gio, &types, gio.g_app_info_get_recommended_for_type);
    let all = common(gio, &types, gio.g_app_info_get_all_for_type);
    // SAFETY: the list is taken whole.
    let every = unsafe { applications(gio, (gio.g_app_info_get_all)()) };
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let icons = IconFolders::new();
    let groups = [
        (ApplicationFit::Recommended, recommended),
        (ApplicationFit::Related, all),
        (
            ApplicationFit::Other,
            every
                .into_iter()
                .map(|app| (id_of(gio, app.1), app))
                .collect(),
        ),
    ];
    for (fit, group) in groups {
        let start = found.len();
        for (id, app) in group {
            // The default stays listed, even when its entry hides it from menus.
            let is_default = default.as_ref() == Some(&id);
            if id.is_empty() || !(is_default || shown(gio, app.1)) || !seen.insert(id.clone()) {
                continue;
            }
            found.push(choice(gio, id, &app, is_default, fit, &icons));
        }
        if fit != ApplicationFit::Recommended {
            found[start..]
                .sort_by_cached_key(|choice: &ApplicationChoice| choice.name.to_lowercase());
        }
    }
    // The default leads, as the application opening the files now.
    if let Some(index) = found.iter().position(|choice| choice.is_default) {
        let default = found.remove(index);
        found.insert(
            0,
            ApplicationChoice {
                fit: ApplicationFit::Recommended,
                ..default
            },
        );
    }
    Ok(found)
}

fn choice(
    gio: &Gio,
    id: String,
    app: &Owned,
    is_default: bool,
    fit: ApplicationFit,
    icons: &IconFolders,
) -> ApplicationChoice {
    // SAFETY: a live application; its name and icon belong to it, the icon text is copied.
    let (name, icon) = unsafe {
        let name = borrowed((gio.g_app_info_get_display_name)(app.1));
        let icon = (gio.g_app_info_get_icon)(app.1);
        let icon = if icon.is_null() {
            None
        } else {
            taken(gio, (gio.g_icon_to_string)(icon))
        };
        (name, icon)
    };
    let name = if name.is_empty() {
        id.trim_end_matches(".desktop").to_owned()
    } else {
        name
    };
    let icon = icon
        .and_then(|icon| icon_file(&String::from_utf8_lossy(&icon), icons))
        .map(ApplicationIcon::File);
    ApplicationChoice {
        id,
        name,
        icon,
        is_default,
        fit,
    }
}

/// The folders an application icon is looked for in, in order, each read once for the
/// whole list of applications rather than probed file by file for each of them.
struct IconFolders(Vec<(PathBuf, HashSet<std::ffi::OsString>)>);

impl IconFolders {
    fn new() -> Self {
        let mut bases = vec![dirs::data_dir().unwrap_or_default()];
        let data_dirs = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
        bases.extend(std::env::split_paths(&data_dirs));
        let home_icons = dirs::home_dir().map(|home| home.join(".icons"));
        const SIZES: [&str; 10] = [
            "scalable", "512x512", "256x256", "128x128", "96x96", "64x64", "48x48", "32x32",
            "24x24", "16x16",
        ];
        let themes = home_icons
            .into_iter()
            .chain(bases.iter().map(|base| base.join("icons")));
        let sized = themes
            .flat_map(|theme| SIZES.map(|size| theme.join("hicolor").join(size).join("apps")));
        let pixmaps = bases.iter().map(|base| base.join("pixmaps"));
        Self(
            sized
                .chain(pixmaps)
                .filter_map(|folder| {
                    let names = std::fs::read_dir(&folder)
                        .ok()?
                        .filter_map(|entry| Some(entry.ok()?.file_name()))
                        .collect();
                    Some((folder, names))
                })
                .collect(),
        )
    }
}

/// The image of a themed icon, from `hicolor` where applications install theirs.
fn icon_file(icon: &str, folders: &IconFolders) -> Option<PathBuf> {
    if icon.starts_with('/') {
        return Some(PathBuf::from(icon)).filter(|path| path.is_file());
    }
    // A themed icon of several names serializes as `. GThemedIcon name…`.
    let names: Vec<&str> = match icon.strip_prefix(". GThemedIcon ") {
        Some(names) => names.split_whitespace().collect(),
        None if icon.starts_with(". ") => return None,
        None => vec![icon],
    };
    for name in names.iter().filter(|name| !name.contains('/')) {
        for (folder, files) in &folders.0 {
            for extension in ["svg", "png"] {
                let file = format!("{name}.{extension}");
                if files.contains(std::ffi::OsStr::new(&file)) {
                    let path = folder.join(file);
                    if path.is_file() {
                        return Some(path);
                    }
                }
            }
        }
    }
    None
}

/// Opens `paths` with the application `id`. Once it has started, `remember` makes it the
/// default for their types, as « Always use for this file type »; otherwise it is
/// recorded as last used, which GIO then recommends. One that fails is neither.
pub(in crate::platform) fn launch(
    id: &str,
    paths: &[String],
    remember: bool,
) -> Result<(), String> {
    let gio = gio().ok_or("GIO is unavailable")?;
    let name = text(id);
    // SAFETY: an identifier; the application returned is owned.
    let app = Owned::new(gio, unsafe { (gio.g_desktop_app_info_new)(name.as_ptr()) })
        .ok_or_else(|| format!("No application {id}"))?;
    start(gio, &app, id, paths)?;
    for content_type in content_types(paths) {
        let content_type = text(&content_type);
        let mut error = std::ptr::null_mut();
        // SAFETY: a live application and a type name; a failure is reported, not fatal.
        unsafe {
            let set = if remember {
                gio.g_app_info_set_as_default_for_type
            } else {
                gio.g_app_info_set_as_last_used_for_type
            };
            if set(app.1, content_type.as_ptr(), &mut error) == 0 && !error.is_null() {
                log::warn!(
                    "Cannot record {id} for a file type: {}",
                    failure(gio, error).message
                );
            }
        }
    }
    Ok(())
}

/// The URI of the file whose name is written as `path`, by its bytes: they may not be UTF-8,
/// and the name without them can be another file's.
fn uri(gio: &'static Gio, path: &str) -> Result<CString, String> {
    let bytes = path_text::decode(path).into_os_string().into_vec();
    let name = CString::new(bytes).map_err(|_| format!("No file {}", path_text::display(path)))?;
    // SAFETY: a path; the file is owned and its URI copied.
    let file = Owned::new(gio, unsafe { (gio.g_file_new_for_path)(name.as_ptr()) });
    file.and_then(|file| unsafe { taken(gio, (gio.g_file_get_uri)(file.1)) })
        .and_then(|uri| CString::new(uri).ok())
        .ok_or_else(|| format!("No address for {}", path_text::display(path)))
}

fn start(gio: &'static Gio, app: &Owned, id: &str, paths: &[String]) -> Result<(), String> {
    let uris: Vec<_> = paths
        .iter()
        .map(|path| uri(gio, path))
        .collect::<Result<_, _>>()?;
    // GIO only reads the list: its cells live here.
    let mut cells: Vec<GList> = uris
        .iter()
        .map(|uri| GList {
            data: uri.as_ptr().cast_mut().cast(),
            next: std::ptr::null_mut(),
            prev: std::ptr::null_mut(),
        })
        .collect();
    let base = cells.as_mut_ptr();
    for index in 0..cells.len() {
        // SAFETY: indices within `cells`, which is not moved while linked.
        unsafe {
            (*base.add(index)).next = if index + 1 < cells.len() {
                base.add(index + 1)
            } else {
                std::ptr::null_mut()
            };
            (*base.add(index)).prev = if index > 0 {
                base.add(index - 1)
            } else {
                std::ptr::null_mut()
            };
        }
    }
    // SAFETY: a new context, released at the end of this call.
    let context = Owned::new(gio, unsafe { (gio.g_app_launch_context_new)() });
    if let (Some(context), Some(variable)) = (&context, crate::platform::linux_gpu::own_variable())
    {
        // Applications choose their GPU for themselves, as from the desktop.
        let variable = text(variable);
        // SAFETY: a live context.
        unsafe { (gio.g_app_launch_context_unsetenv)(context.1, variable.as_ptr()) };
    }
    let mut error = std::ptr::null_mut();
    let list = if cells.is_empty() {
        std::ptr::null_mut()
    } else {
        base
    };
    let context = context
        .as_ref()
        .map_or(std::ptr::null_mut(), |context| context.1);
    // SAFETY: the application, a desktop entry, the list and the context outlive the call;
    // GIO reaps the spawned process itself, or asks a D-Bus activatable application to open
    // the files. The setup only restores the open file limit, by system calls.
    let launched = unsafe {
        (gio.g_desktop_app_info_launch_uris_as_manager)(
            app.1,
            list,
            context,
            SPAWN_SEARCH_PATH,
            Some(crate::platform::linux_open_files::restore_in_child),
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut error,
        )
    };
    if launched == 0 {
        // SAFETY: GIO filled the error on failure.
        return Err(if error.is_null() {
            format!("{id} did not start")
        } else {
            unsafe { failure(gio, error) }.message
        });
    }
    Ok(())
}

/// Opens `path` in the application of `content_type`, else of plain text, remembering
/// nothing; false when there is none.
pub(in crate::platform) fn show(path: &str, content_type: &str) -> Result<bool, String> {
    let gio = gio().ok_or("GIO is unavailable")?;
    for content_type in [content_type, "text/plain"] {
        let name = text(content_type);
        // SAFETY: a type name; the application returned is owned.
        let app = Owned::new(gio, unsafe {
            (gio.g_app_info_get_default_for_type)(name.as_ptr(), 0)
        });
        if let Some(app) = app {
            let id = id_of(gio, app.1);
            start(gio, &app, &id, &[path.to_owned()])?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// `G_SPAWN_SEARCH_PATH`, the flags `g_app_info_launch_uris` spawns with.
const SPAWN_SEARCH_PATH: std::ffi::c_uint = 1 << 2;

/// Oxyde's desktop entry, as its packages and install.sh name it.
const OXYDE_ENTRY: &str = "io.github.Carlton2001.Oxyde.desktop";
const FOLDER_TYPE: &str = "inode/directory";

/// The application other programs open folders with, by its identifier.
fn folder_default(gio: &'static Gio) -> Option<String> {
    let folder = text(FOLDER_TYPE);
    // SAFETY: a type name; the application returned is owned.
    let app = Owned::new(gio, unsafe {
        (gio.g_app_info_get_default_for_type)(folder.as_ptr(), 0)
    })?;
    Some(id_of(gio, app.1)).filter(|id| !id.is_empty())
}

fn desktop_entry(gio: &'static Gio, id: &str) -> Option<Owned> {
    let id = text(id);
    // SAFETY: an identifier; the application returned is owned.
    Owned::new(gio, unsafe { (gio.g_desktop_app_info_new)(id.as_ptr()) })
}

/// The program Oxyde's desktop entry starts, which a D-Bus service file can start too.
pub(in crate::platform) fn oxyde_executable() -> Option<PathBuf> {
    let gio = gio()?;
    let app = desktop_entry(gio, OXYDE_ENTRY)?;
    // SAFETY: a live application; the string belongs to it.
    let program = unquoted(&unsafe { borrowed((gio.g_app_info_get_executable)(app.1)) });
    in_path(&program, std::env::var_os("PATH").as_deref())
}

/// The program as an absolute path: packages write `Exec=oxyde`, which the session
/// finds in `PATH`, and a D-Bus service file needs the full path.
fn in_path(program: &str, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let program = PathBuf::from(program);
    if program.is_absolute() {
        return Some(program);
    }
    if program.components().count() != 1 {
        return None;
    }
    std::env::split_paths(path?)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(&program))
        .find(|candidate| candidate.is_file())
}

/// GIO gives the program as `Exec` wrote it: a quoted path, as `install.sh` writes for
/// spaces, keeps its quotes. The Desktop Entry specification's quoting is undone here.
fn unquoted(program: &str) -> String {
    let Some(inner) = program
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return program.to_owned();
    };
    let mut text = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => text.extend(chars.next()),
            _ => text.push(c),
        }
    }
    text
}

/// Whether other applications open folders with Oxyde; None without an entry to name.
pub(in crate::platform) fn opens_folders() -> Option<bool> {
    let gio = gio()?;
    desktop_entry(gio, OXYDE_ENTRY)?;
    Some(folder_default(gio).as_deref() == Some(OXYDE_ENTRY))
}

/// Makes Oxyde the default for folders in the user's `mimeapps.list` and returns the
/// application it replaces. Turned off, gives folders back to `previous` when it is
/// still installed, or forgets the user's folder associations so the system's default,
/// Nautilus or Dolphin, returns.
pub(in crate::platform) fn open_folders(
    enabled: bool,
    previous: Option<&str>,
) -> Result<Option<String>, String> {
    let gio = gio().ok_or("GIO is unavailable")?;
    let folder = text(FOLDER_TYPE);
    let replaced = folder_default(gio).filter(|id| id != OXYDE_ENTRY);
    let target = if enabled {
        Some(
            desktop_entry(gio, OXYDE_ENTRY)
                .ok_or_else(|| format!("No application {OXYDE_ENTRY}"))?,
        )
    } else {
        previous
            .filter(|id| *id != OXYDE_ENTRY)
            .and_then(|id| desktop_entry(gio, id))
    };
    match target {
        Some(app) => {
            let mut error = std::ptr::null_mut();
            // SAFETY: a live application and a type name; GIO fills the error on failure.
            if unsafe {
                (gio.g_app_info_set_as_default_for_type)(app.1, folder.as_ptr(), &mut error)
            } == 0
            {
                return Err(if error.is_null() {
                    "Cannot change the default for folders".into()
                } else {
                    unsafe { failure(gio, error) }.message
                });
            }
        }
        // SAFETY: a type name.
        None => unsafe { (gio.g_app_info_reset_type_associations)(folder.as_ptr()) },
    }
    Ok(if enabled { replaced } else { None })
}

#[cfg(test)]
#[path = "applications/tests/icons.rs"]
mod tests;

#[cfg(test)]
#[path = "applications/tests/executable.rs"]
mod executable_tests;
