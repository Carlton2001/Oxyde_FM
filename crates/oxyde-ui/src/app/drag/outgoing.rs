//! Files offered to other applications when a drag leaves the window. GPUI hands the
//! gesture to Wayland, whose compositor then shows no preview of it; the receiver does
//! the copy or the move itself, as from Nautilus. Archive members are written only once
//! dropped (`export`), and copied only. Its X11 backend cannot offer files, so a drag
//! there stays inside Oxyde; Windows has its own OLE session.
use super::super::{FileDragData, OxydeApp};
#[cfg(not(target_os = "windows"))]
use crate::platform::{platform, DRAG_EXTRACTION_TYPES};
#[cfg(not(target_os = "windows"))]
use futures::StreamExt;
#[cfg(not(target_os = "windows"))]
use gpui::FilePromise;
use gpui::{App, Entity, ExternalDragPayload, FileDragPaths, Window};
#[cfg(not(target_os = "windows"))]
use oxyde_platform_api::models::FileEntry;
#[cfg(not(target_os = "windows"))]
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "windows"))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// The paths among `dragged` that are members of archives, as the listing `listed` says, so
/// that a real file in a folder named like an archive is not one. Without an entry there,
/// the name decides, unless `dragged` comes from the sidebar, whose folders are all real.
/// On the UI thread: nothing is read from the disk.
#[cfg(not(target_os = "windows"))]
fn members<'l>(
    dragged: &[String],
    sidebar: bool,
    listed: impl Iterator<Item = &'l FileEntry>,
) -> HashSet<String> {
    let wanted: HashSet<&str> = dragged.iter().map(String::as_str).collect();
    let listed: HashMap<&str, bool> = listed
        .filter(|file| wanted.contains(file.path.as_str()))
        .map(|file| (file.path.as_str(), file.archive_path.is_some()))
        .collect();
    dragged
        .iter()
        .filter(|path| {
            listed
                .get(path.as_str())
                .copied()
                .unwrap_or_else(|| !sidebar && super::export::named_as_member(path))
        })
        .cloned()
        .collect()
}

/// Whether `dragged` holds a link, or a path that `listed` does not tell from one: its
/// `members` are written as files. The portal would hand receivers what a link leads to, which
/// a move would then take. On the UI thread: nothing is read from the disk.
#[cfg(not(target_os = "windows"))]
fn may_hold_links<'l>(
    dragged: &[String],
    members: &HashSet<String>,
    listed: impl Iterator<Item = &'l FileEntry>,
) -> bool {
    let mut unknown: HashSet<&str> = dragged
        .iter()
        .filter(|path| !members.contains(*path))
        .map(String::as_str)
        .collect();
    for file in listed {
        if !file.is_symlink {
            unknown.remove(file.path.as_str());
        }
    }
    !unknown.is_empty()
}

/// Everything or nothing: a partial drop would look complete. Archive members need
/// materializing first and names that are not UTF-8 cannot be operated on yet.
fn offered_paths(paths: &[String], member: impl Fn(&str) -> bool) -> Option<Vec<PathBuf>> {
    paths
        .iter()
        .map(|path| {
            let offered = !path.is_empty()
                && Path::new(path).is_absolute()
                && !oxyde_core::utils::path_text::is_encoded(path)
                && !member(path);
            offered.then(|| PathBuf::from(path))
        })
        .collect()
}

/// Called at most once per drag, when the pointer leaves the window.
pub(crate) fn resolver(
    app: Entity<OxydeApp>,
) -> impl Fn(&FileDragData, &mut Window, &mut App) -> Option<ExternalDragPayload> + 'static {
    move |data, _, cx| {
        // Other applications would take a trashed item's content without its record.
        if data.from_trash {
            return None;
        }
        #[cfg(not(target_os = "windows"))]
        let (members, by_path_only, on_hover) = {
            let pane = app.read(cx).state.find_pane(&data.source_pane_id);
            let listed = pane
                .into_iter()
                .flat_map(|pane| pane.tabs.iter())
                .flat_map(|tab| tab.files.iter());
            let sidebar = data.source_pane_id == "sidebar";
            let members = members(&data.paths, sidebar, listed.clone());
            let links = may_hold_links(&data.paths, &members, listed.clone());
            let on_hover = super::export::quickly_written(&members, listed);
            (members, links, on_hover)
        };
        #[cfg(not(target_os = "windows"))]
        let member = |path: &str| members.contains(path);
        #[cfg(not(target_os = "windows"))]
        if let Some(export) = super::export::Export::of(&data.paths, member) {
            let mut promise = promised(export, data.paths.to_vec(), &app, cx);
            if by_path_only {
                promise = promise.by_path_only();
            }
            if on_hover {
                promise = promise.written_on_hover();
            }
            return Some(ExternalDragPayload::Promised(promise));
        }
        // Elsewhere nothing is offered from here: Windows has its own session.
        #[cfg(target_os = "windows")]
        let member = {
            let _ = (&app, cx);
            super::export::named_as_member
        };
        // The flag tells macOS about folders; Wayland only sends URIs.
        let entries = offered_paths(&data.paths, member)?
            .into_iter()
            .map(|path| (path, false));
        let paths = FileDragPaths::new(entries);
        #[cfg(not(target_os = "windows"))]
        let paths = if by_path_only {
            paths.by_path_only()
        } else {
            paths
        };
        Some(ExternalDragPayload::Files(paths))
    }
}

/// The members of `export`, written to its staging once another application takes them,
/// or into the folder of a receiver that asks for that.
#[cfg(not(target_os = "windows"))]
fn promised(
    export: super::export::Export,
    members: Vec<String>,
    app: &Entity<OxydeApp>,
    cx: &App,
) -> FilePromise {
    let (app, cx) = (app.downgrade(), cx.to_async());
    // Dolphin reads the list while hovered, before anything is written: it gives a folder.
    let (folders, mut asked) = futures::channel::mpsc::unbounded::<String>();
    // Set by the call itself, ahead of anything this thread does about it.
    let extracted = Arc::new(AtomicBool::new(false));
    let asked_for = extracted.clone();
    let extraction = platform().serve_drag_extraction(Box::new(move |folder| {
        asked_for.store(true, Ordering::Release);
        let _ = folders.unbounded_send(folder);
    }));
    let target = app.clone();
    cx.spawn(async move |cx| {
        let Some(folder) = asked.next().await else {
            return;
        };
        if let Some(app) = target.upgrade() {
            app.update(cx, |app, cx| app.extract_dragged(members, folder, cx));
        }
    })
    .detach();
    let mixed = export.mixed();
    let promise = FilePromise::new(move |receiver| {
        let (app, export) = (app.clone(), export.clone());
        cx.spawn(async move |cx| {
            // Without the window's application, the receiver dropped gets nothing.
            let Some(app) = app.upgrade() else {
                return;
            };
            let state = receiver.state();
            app.update(cx, |app, cx| {
                app.write_export(
                    export,
                    move || state.get(),
                    move |paths| receiver.deliver(paths),
                    cx,
                )
            });
        })
        .detach();
    });
    let promise = match extraction {
        Some(answer) => promise
            .offering(&DRAG_EXTRACTION_TYPES, move |kind| answer(kind))
            .taken_when(move || extracted.load(Ordering::Acquire)),
        None => promise,
    };
    if mixed {
        promise.copying_only()
    } else {
        promise
    }
}

#[cfg(all(test, unix))]
#[path = "tests/outgoing.rs"]
mod tests;
