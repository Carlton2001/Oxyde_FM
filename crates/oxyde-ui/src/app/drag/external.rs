//! Shared external-file targets for lists, folders, sidebar and tabs.
use super::super::OxydeApp;
use crate::platform::FileDropEffect;
use crate::theme::ThemeContext;
use gpui::{prelude::*, *};
use std::cell::RefCell;
use std::rc::Rc;

pub(crate) struct ExternalDropState {
    pub effect: FileDropEffect,
    pub can_copy: bool,
    pub can_move: bool,
    pub can_link: bool,
    pub submitted: bool,
    /// Dragged with the secondary button: the drop opens a menu of operations.
    pub secondary: bool,
    /// Files a source provides as streams, handed over at Drop only.
    pub streamed: Option<crate::platform::StreamedFiles>,
    /// They exist nowhere until then.
    pub virtual_files: bool,
    directory_paths: Vec<String>,
    directories: Vec<String>,
    directory_lease: std::rc::Rc<()>,
}
impl Default for ExternalDropState {
    fn default() -> Self {
        Self {
            effect: FileDropEffect::None,
            can_copy: true,
            // Windows reads the source's allowed effects from OLE. GPUI's Wayland and X11
            // targets only negotiate Copy, so a Linux drop must never remove its source.
            can_move: cfg!(target_os = "windows"),
            can_link: cfg!(target_os = "windows"),
            submitted: false,
            secondary: false,
            streamed: None,
            virtual_files: false,
            directory_paths: Vec::new(),
            directories: Vec::new(),
            directory_lease: std::rc::Rc::new(()),
        }
    }
}

/// The same drag is examined at each movement and frame: its paths are converted,
/// and filtered for each target under it, once.
#[derive(Default)]
struct Converted {
    source: Vec<std::path::PathBuf>,
    paths: Rc<Vec<String>>,
    /// The few targets a drag passed over lately, latest last.
    transfers: Vec<(String, Rc<Transfers>)>,
}

/// What a drag would bring to one target.
#[derive(Default)]
struct Transfers {
    paths: Vec<String>,
    /// Whether some come from another volume than the target's, and the mount points it was
    /// told from: asked at each movement and frame.
    crossing: RefCell<Option<(super::volumes::MountPoints, bool)>>,
}

impl Transfers {
    fn crosses(&self, target: &str) -> bool {
        let points = super::volumes::MountPoints::now();
        if let Some((known, crossing)) = &*self.crossing.borrow() {
            if *known == points {
                return *crossing;
            }
        }
        let crossing = self
            .paths
            .iter()
            .any(|source| super::drives_differ(source, target));
        self.crossing.replace(Some((points, crossing)));
        crossing
    }
}

thread_local! {
    static CONVERTED: RefCell<Converted> = RefCell::default();
}

pub(in crate::app) fn paths(data: &ExternalPaths) -> Rc<Vec<String>> {
    CONVERTED.with_borrow_mut(|cached| {
        let source = data.paths();
        let same = cached.source.len() == source.len()
            && cached
                .source
                .iter()
                .zip(source)
                .all(|(old, new)| old.as_os_str() == new.as_os_str());
        if !same {
            *cached = Converted {
                source: source.to_vec(),
                paths: Rc::new(convert(source)),
                transfers: Vec::new(),
            };
        }
        cached.paths.clone()
    })
}

fn convert(source: &[std::path::PathBuf]) -> Vec<String> {
    source
        .iter()
        .map(|path| {
            use oxyde_core::utils::path_text::{encode, is_encoded};
            // Only `encode` may write the NUL of a name that is not valid Unicode.
            let whole = path.is_absolute() && !is_encoded(&path.to_string_lossy());
            whole.then(|| encode(path))
        })
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

fn transfer_paths(data: &ExternalPaths, target: &str) -> Rc<Transfers> {
    let sources = paths(data);
    CONVERTED.with_borrow_mut(|cached| {
        if let Some((_, known)) = cached.transfers.iter().find(|(known, _)| known == target) {
            return known.clone();
        }
        let found = Rc::new(Transfers {
            paths: transfers(&sources, target),
            crossing: RefCell::default(),
        });
        if cached.transfers.len() == 4 {
            cached.transfers.remove(0);
        }
        cached.transfers.push((target.to_owned(), found.clone()));
        found
    })
}

fn transfers(sources: &[String], target: &str) -> Vec<String> {
    if !std::path::Path::new(target).is_absolute() || target.contains("://") {
        return Vec::new();
    }
    #[cfg(target_os = "windows")]
    let folded = target.replace('\\', "/").to_lowercase();
    #[cfg(not(target_os = "windows"))]
    let folded = target;
    super::actionable_drop_paths(sources.to_vec(), target)
        .into_iter()
        .filter(|source| {
            #[cfg(target_os = "windows")]
            let source = source.replace('\\', "/").to_lowercase();
            !folded.starts_with(&format!("{}/", source.trim_end_matches('/')))
        })
        .collect()
}

fn choose_effect(
    transfers: &Transfers,
    target: &str,
    modifiers: Modifiers,
    state: &ExternalDropState,
) -> FileDropEffect {
    let paths = &transfers.paths;
    if paths.is_empty() {
        return FileDropEffect::None;
    }
    // Keyboard focus stays with the Wayland/X11 source, which applies modifiers itself.
    let modifiers = if cfg!(target_os = "windows") {
        modifiers
    } else {
        Modifiers::default()
    };
    if super::drag_link_override(modifiers) {
        let linkable = crate::app::new_link::linkable;
        let links = state.can_link && linkable(target) && paths.iter().all(|path| linkable(path));
        return if links {
            FileDropEffect::Link
        } else {
            FileDropEffect::None
        };
    }
    let copy = super::drag_copy_override(modifiers).unwrap_or_else(|| transfers.crosses(target));
    match (
        copy,
        state.can_copy,
        state.can_move,
        super::drag_copy_override(modifiers).is_some(),
    ) {
        (true, true, _, _) | (false, true, false, false) => FileDropEffect::Copy,
        (false, _, true, _) | (true, false, true, false) => FileDropEffect::Move,
        _ => FileDropEffect::None,
    }
}

/// Nothing is dropped where nothing can be written: the source shows a refusal.
fn drop_effect(
    transfers: &Transfers,
    target: &str,
    modifiers: Modifiers,
    app: &OxydeApp,
) -> FileDropEffect {
    let paths = &transfers.paths;
    if app.refuses_drop_of(paths, target) {
        return FileDropEffect::None;
    }
    let state = &app.external_drop;
    let effect = choose_effect(transfers, target, modifiers, state);
    let source = paths
        .first()
        .and_then(|path| std::path::Path::new(path).parent())
        .map(|parent| parent.to_string_lossy());
    let asked = cfg!(target_os = "windows") && super::drag_copy_override(modifiers).is_some();
    let copies = source.as_deref().is_some_and(|folder| {
        app.refuses_writes(folder) || !asked && app.needs_administrator(folder)
    });
    if effect == FileDropEffect::Move && state.can_copy && copies {
        return FileDropEffect::Copy;
    }
    effect
}

pub(crate) trait FileDropTargetExt: InteractiveElement + Sized {
    fn external_file_drop(self, app: Entity<OxydeApp>, target: String) -> Self {
        self.on_drag_move::<ExternalPaths>({
            let app = app.clone();
            let target = target.clone();
            move |event, _, cx| {
                if !event.bounds.contains(&event.event.position) {
                    return;
                }
                let transfers = transfer_paths(event.drag(cx), &target);
                app.update(cx, |app, cx| {
                    let effect = drop_effect(&transfers, &target, event.event.modifiers, app);
                    app.external_drop.effect = effect;
                    if effect != FileDropEffect::None {
                        app.drag_target_default_copy = effect == FileDropEffect::Copy;
                        app.sync_pointer_modifiers(event.event.modifiers, cx);
                        app.update_drag_copy_mode(cx);
                    }
                });
            }
        })
        .drag_over::<ExternalPaths>({
            let app = app.clone();
            let target = target.clone();
            move |style, data, window, cx| {
                if drop_effect(
                    &transfer_paths(data, &target),
                    &target,
                    window.modifiers(),
                    app.read(cx),
                ) == FileDropEffect::None
                {
                    style
                } else {
                    style.bg(cx.theme().drag_hover)
                }
            }
        })
        .on_drop(move |data: &ExternalPaths, window, cx| {
            let transfers = transfer_paths(data, &target);
            app.update(cx, |app, cx| {
                let effect = drop_effect(&transfers, &target, window.modifiers(), app);
                let paths = &transfers.paths;
                app.external_drop.effect = effect;
                if effect == FileDropEffect::None || app.external_drop.submitted {
                    return;
                }
                app.external_drop.submitted = true;
                if app.external_drop.secondary {
                    // The source is told nothing: Oxyde runs what the menu chooses.
                    app.external_drop.effect = FileDropEffect::None;
                    let drop = match app.external_drop.streamed.take() {
                        Some(streamed) => super::PendingDrop::streamed(streamed, target.clone()),
                        None => super::PendingDrop::new(
                            paths.to_vec(),
                            target.clone(),
                            app.external_drop.can_move,
                        ),
                    };
                    app.open_drop_menu(drop, cx);
                } else if let Some(streamed) = app.external_drop.streamed.take() {
                    // Never a move: the source keeps its files (`can_move` is false).
                    if effect == FileDropEffect::Copy {
                        app.import_streamed_files(streamed, target.clone(), cx);
                    }
                } else if effect == FileDropEffect::Link {
                    app.create_links_into(paths.to_vec(), target.clone(), cx);
                } else if effect == FileDropEffect::Copy {
                    app.execute_file_copy(paths.to_vec(), target.clone(), cx);
                } else {
                    app.execute_file_move(paths.to_vec(), target.clone(), cx);
                }
            });
        })
    }

    fn external_tab_drop(self, app: Entity<OxydeApp>, pane: String) -> Self {
        self.on_drag_move::<ExternalPaths>({
            let app = app.clone();
            move |event, _, cx| {
                if event.bounds.contains(&event.event.position) {
                    let paths = paths(event.drag(cx));
                    app.update(cx, |app, cx| {
                        #[cfg(target_os = "windows")]
                        if let Some(folders) = app.dragged_member_folders(&paths) {
                            app.external_drop.directory_paths = paths.to_vec();
                            app.external_drop.directories = folders;
                        }
                        if app.external_drop.directory_paths != *paths {
                            app.external_drop.directory_paths = paths.to_vec();
                            let paths = paths.to_vec();
                            app.external_drop.directories.clear();
                            app.external_drop.directory_lease = std::rc::Rc::new(());
                            let lease = app.external_drop.directory_lease.clone();
                            cx.spawn(async move |app, cx| {
                                let directories = tokio::task::spawn_blocking(move || {
                                    paths
                                        .into_iter()
                                        .filter(|path| std::path::Path::new(path).is_dir())
                                        .collect::<Vec<_>>()
                                })
                                .await
                                .unwrap_or_default();
                                let _ = app.update(cx, |app, cx| {
                                    if std::rc::Rc::ptr_eq(
                                        &lease,
                                        &app.external_drop.directory_lease,
                                    ) {
                                        app.external_drop.directories = directories;
                                        cx.notify();
                                    }
                                });
                            })
                            .detach();
                        }
                        app.external_drop.effect = if app.external_drop.can_copy
                            && !app.external_drop.directories.is_empty()
                        {
                            FileDropEffect::Copy
                        } else {
                            FileDropEffect::None
                        };
                    });
                }
            }
        })
        .on_drop(move |data: &ExternalPaths, _, cx| {
            let paths = paths(data);
            app.update(cx, |app, cx| {
                if app.external_drop.submitted
                    || !app.external_drop.can_copy
                    || app.external_drop.directory_paths != *paths
                    || app.external_drop.directories.is_empty()
                {
                    app.external_drop.effect = FileDropEffect::None;
                    return;
                }
                app.external_drop.submitted = true;
                app.external_drop.effect = FileDropEffect::Copy;
                let directories = app.external_drop.directories.clone();
                if app.state.find_pane(&pane).is_none() {
                    return;
                }
                for path in directories {
                    app.add_tab(&pane, path, false, cx);
                }
            });
        })
    }
}
impl<T: InteractiveElement> FileDropTargetExt for T {}

#[cfg(test)]
#[path = "tests/external.rs"]
mod tests;
