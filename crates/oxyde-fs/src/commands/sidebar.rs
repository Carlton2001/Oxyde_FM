use crate::models::{CommandError, SidebarNode};
use crate::utils::path_security::validate_path;
use crate::utils::path_text;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Whether `entry` is known to be no folder from the listing alone: under Unix, asking for
/// its metadata is a round trip on a share. Windows gives them with the listing, and only
/// they tell a junction.
fn is_file(entry: &fs::DirEntry) -> bool {
    cfg!(unix)
        && entry
            .file_type()
            .is_ok_and(|kind| !kind.is_dir() && !kind.is_symlink())
}

/// How an entry is a folder of the tree: `Some(true)` for a link to one (a junction, a
/// folder link, or a symbolic link to a folder under Unix), as in the listing.
fn tree_folder(path: &Path, metadata: &fs::Metadata, is_reparse_point: bool) -> Option<bool> {
    if crate::models::file_entry::is_directory_link(metadata, is_reparse_point) {
        return Some(true);
    }
    if metadata.is_dir() {
        return Some(is_reparse_point);
    }
    // Followed once, for the link itself: a dangling one or a link to a file is not a folder.
    (metadata.is_symlink() && cfg!(unix) && fs::metadata(path).is_ok_and(|target| target.is_dir()))
        .then_some(true)
}

/// Whether `path` holds a folder, a link to one included, to show its arrow.
fn holds_folder(path: &Path) -> bool {
    fs::read_dir(path).is_ok_and(|entries| {
        entries
            .filter_map(Result::ok)
            .any(|entry| match entry.file_type() {
                Ok(kind) if kind.is_dir() => true,
                Ok(kind) => kind.is_symlink() && cfg!(unix) && entry.path().is_dir(),
                Err(_) => false,
            })
    })
}

pub async fn get_sidebar_nodes(path: String) -> Result<Vec<SidebarNode>, CommandError> {
    get_sidebar_nodes_known(path, std::collections::HashMap::new()).await
}

/// As `get_sidebar_nodes`, but a folder found in `known` keeps the arrow given there
/// instead of being opened again: each opening is a round trip on a network share.
pub async fn get_sidebar_nodes_known(
    path: String,
    known: std::collections::HashMap<String, bool>,
) -> Result<Vec<SidebarNode>, CommandError> {
    tokio::task::spawn_blocking(move || get_sidebar_nodes_blocking(path, &known))
        .await
        .map_err(|e| CommandError::IoError(e.to_string()))?
}

fn get_sidebar_nodes_blocking(
    path: String,
    known: &std::collections::HashMap<String, bool>,
) -> Result<Vec<SidebarNode>, CommandError> {
    if crate::platform::platform().is_portable_path(&path) {
        return portable_nodes(&path);
    }
    // A name that is not UTF-8 comes and goes as `path_text` writes it.
    let pb = path_text::decode(&validate_path(&path)?.to_string_lossy());

    if !pb.is_dir() {
        return Err(CommandError::PathError(format!(
            "Path is not a directory: {}",
            path
        )));
    }

    let entries = fs::read_dir(&pb).map_err(|e| CommandError::IoError(e.to_string()))?;
    let mut nodes = Vec::new();
    let attributes = crate::utils::visibility::DirectoryAttributes::load(&pb);
    // As on Windows, each folder of a phone shows an arrow.
    let presumed = crate::platform::platform()
        .lists_file_by_file(&pb)
        .then_some(true);

    for entry in entries.filter_map(|e| e.ok()) {
        if is_file(&entry) {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };

        let name = entry.file_name().to_string_lossy().to_string();
        let (is_hidden, is_system, is_reparse_point) = attributes.of(&metadata, &name);
        let node_path = entry.path();
        if tree_folder(&node_path, &metadata, is_reparse_point).is_none() {
            continue;
        }
        let node_path_text = path_text::encode(&node_path);
        let node_has_subdirs = known
            .get(&node_path_text)
            .copied()
            .or(presumed)
            .unwrap_or_else(|| holds_folder(&node_path));

        nodes.push(SidebarNode {
            name,
            path: node_path_text,
            is_hidden,
            is_system,
            has_subdirs: node_has_subdirs,
        });
    }

    // Sort by name case-insensitive
    nodes.sort_by_cached_key(|node| node.name.to_lowercase());

    Ok(nodes)
}

/// Whether each of `subfolders`, which a listing of `folder` just named, shows an arrow: what
/// `get_sidebar_nodes` answers, without listing `folder` a second time. Fails once `folder`
/// can no longer be reached, or `stop` is set. Blocking.
pub fn subfolder_arrows(
    folder: &str,
    subfolders: Vec<String>,
    stop: &AtomicBool,
) -> Result<Vec<(String, bool)>, CommandError> {
    let pb = path_text::decode(folder);
    // Gone, its subfolders would all pass for empty.
    if !pb.is_dir() {
        return Err(CommandError::PathError(format!(
            "Path is not a directory: {folder}"
        )));
    }
    let presumed = crate::platform::platform().lists_file_by_file(&pb);
    subfolders
        .into_iter()
        .map(|path| {
            if stop.load(Ordering::Relaxed) {
                return Err(CommandError::Other("Arrows no longer wanted".into()));
            }
            let arrow = presumed || holds_folder(&path_text::decode(&path));
            Ok((path, arrow))
        })
        .collect()
}

/// The folders of a phone or camera. Each shows an arrow, as in Explorer: knowing whether
/// it holds a folder would list it whole.
fn portable_nodes(path: &str) -> Result<Vec<SidebarNode>, CommandError> {
    let entries = crate::platform::platform().list_portable(path, Default::default())?;
    let mut nodes: Vec<_> = entries
        .into_iter()
        .filter(|entry| entry.is_dir)
        .map(|entry| SidebarNode {
            name: entry.name,
            path: entry.path,
            is_hidden: entry.is_hidden,
            is_system: entry.is_system,
            has_subdirs: true,
        })
        .collect();
    nodes.sort_by_cached_key(|node| node.name.to_lowercase());
    Ok(nodes)
}

/// Reads the folders under `path` for « Expand all ». Setting `cancel` stops the walk
/// between two folders and returns an error.
pub async fn get_subtree_nodes(
    path: String,
    show_hidden: bool,
    show_system: bool,
    cancel: Arc<AtomicBool>,
) -> Result<std::collections::HashMap<String, Vec<SidebarNode>>, CommandError> {
    // The path checks touch the file system, which may stall on a disconnected share.
    tokio::task::spawn_blocking(move || {
        let pb = path_text::decode(&validate_path(&path)?.to_string_lossy());
        if !pb.is_dir() {
            return Err(CommandError::PathError(format!(
                "Path is not a directory: {}",
                path
            )));
        }
        get_subtree_nodes_blocking(pb, show_hidden, show_system, &cancel)
    })
    .await
    .map_err(|error| CommandError::IoError(error.to_string()))?
}

/// Folders read by one « Expand all », so a root of the whole disk stays bounded.
const MAX_BULK_FOLDERS: usize = 20_000;

fn get_subtree_nodes_blocking(
    pb: std::path::PathBuf,
    show_hidden: bool,
    show_system: bool,
    cancel: &AtomicBool,
) -> Result<std::collections::HashMap<String, Vec<SidebarNode>>, CommandError> {
    let cancelled = || CommandError::Other("Expand all cancelled".into());
    let mut result = std::collections::HashMap::new();
    // The file systems on the way down, by device: a bind mount can show one again.
    let devices = vec![device(&fs::metadata(&pb).ok())];
    let mut stack = vec![(pb, devices)];

    while let Some((current_pb, devices)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        // « Expand all » on a huge tree returns what it has found so far.
        if result.len() >= MAX_BULK_FOLDERS {
            break;
        }
        let current_path_str = path_text::encode(&current_pb);

        let entries = match fs::read_dir(&current_pb) {
            Ok(e) => e,
            Err(_) => continue,
        };

        let mut nodes = Vec::new();
        let attributes = crate::utils::visibility::DirectoryAttributes::load(&current_pb);
        for entry in entries.filter_map(|e| e.ok()) {
            // Each folder also lists its children: a large one takes a while.
            if cancel.load(Ordering::Relaxed) {
                return Err(cancelled());
            }
            if is_file(&entry) {
                continue;
            }
            let metadata = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };

            let name = entry.file_name().to_string_lossy().to_string();
            let (is_hidden, is_system, is_reparse_point) = attributes.of(&metadata, &name);
            let node_path = entry.path();
            let Some(link) = tree_folder(&node_path, &metadata, is_reparse_point) else {
                continue;
            };
            let node_has_subdirs = holds_folder(&node_path);
            let node_device = device(&Some(metadata));

            nodes.push((
                SidebarNode {
                    name,
                    path: path_text::encode(&node_path),
                    is_hidden,
                    is_system,
                    has_subdirs: node_has_subdirs,
                },
                link,
                node_device,
            ));
        }

        nodes.sort_by_cached_key(|(node, _, _)| node.name.to_lowercase());

        // Push subdirs to stack before moving nodes into result. A link keeps its
        // arrow but is not walked into, which could loop; it opens on its own.
        for (node, link, node_device) in &nodes {
            if node.has_subdirs
                && !link
                && (show_hidden || !node.is_hidden)
                && (show_system || !node.is_system)
                && !shows_again(&devices, *node_device)
                && !is_bulk_expand_excluded(&node.path, &node.name)
            {
                let mut devices = devices.clone();
                if devices.last() != Some(node_device) {
                    devices.push(*node_device);
                }
                stack.push((path_text::decode(&node.path), devices));
            }
        }

        result.insert(
            current_path_str,
            nodes.into_iter().map(|(node, _, _)| node).collect(),
        );
    }

    Ok(result)
}

/// The device of a folder, where the system names one.
fn device(metadata: &Option<fs::Metadata>) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.as_ref().map(MetadataExt::dev)
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

/// A mount that shows again a file system met higher up, as WSL's `/mnt/wslg/distro`
/// shows `/`: walking it would list the same tree a second time. It opens on its own.
fn shows_again(devices: &[Option<u64>], device: Option<u64>) -> bool {
    device.is_some() && devices.last() != Some(&device) && devices.contains(&device)
}

fn is_bulk_expand_excluded(path: &str, name: &str) -> bool {
    crate::platform::platform().bulk_expand_excluded(path, name)
}

#[cfg(test)]
#[path = "sidebar/tests/arrows.rs"]
mod arrows_tests;

#[cfg(test)]
#[path = "sidebar/tests/expand_all.rs"]
mod expand_all_tests;

#[cfg(all(test, unix))]
#[path = "sidebar/tests/links.rs"]
mod links_tests;
