//! Files dropped on a file: a program opens them, a Windows shortcut to a folder receives
//! them as the folder would. What a file takes is read off the UI thread as a drag passes
//! over its name or its card, once per drag, and nothing at each move depends on how many
//! files the drag carries.
use super::super::{FileDragData, OxydeApp};
use super::external::FileDropTargetExt;
use crate::platform::{platform, DropOnFile, FileDropEffect};
use gpui::{prelude::*, *};
use oxyde_platform_api::models::FileEntry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How far Oxyde's own drag travels before a program of its own folder takes it: a press
/// that slips onto the next name starts nothing.
const MOVED: f32 = 4.0;

/// The drag in progress, as the files it passes over see it.
#[derive(Default)]
pub(crate) struct ProgramDrop {
    /// What it carries, and the same as paths compare.
    carried: Rc<Vec<String>>,
    carries: HashSet<PathBuf>,
    /// The list of another application's drag `carried` was made from.
    source: Option<(usize, usize)>,
    /// A program can be given all of it.
    receivable: bool,
    /// Where the pointer and the button allow a program: not while the drop asks what to
    /// do, nor for files that exist only once dropped.
    allowed: bool,
    /// The drag is another application's.
    external: bool,
    /// Where Oxyde's own drag started, and the folder of what it carries.
    origin: Option<(Point<Pixels>, PathBuf)>,
    /// What each file passed over takes; None while it is read.
    read: HashMap<String, Option<Option<Rc<DropOnFile>>>>,
    /// The file under the pointer, as hit tested, and the one before this move.
    over: Option<Over>,
    left: Option<Over>,
    /// The program a release happens on.
    released_on: Option<String>,
    /// What is being read, one for each place that could keep a probe waiting. It
    /// outlives the drag.
    probing: HashSet<String>,
    /// Counts the drags: a file read for an ended one is not kept.
    drag: u64,
}

pub(crate) struct ExternalDrag {
    source: (usize, usize),
    paths: Rc<Vec<String>>,
}

struct Over {
    path: String,
    name: String,
    position: Point<Pixels>,
    /// For a folder's shortcut, whether the folder refuses this drag.
    refused: Option<bool>,
}

/// What the rows and cards of a list show of the drag.
#[derive(Clone, Default)]
pub(crate) struct ProgramRows {
    takes: Rc<HashMap<String, Rc<DropOnFile>>>,
    /// The file under the pointer that would take a release, to highlight.
    over: Option<String>,
}

impl ProgramRows {
    pub(crate) fn takes(&self, path: &str) -> Option<Rc<DropOnFile>> {
        self.takes.get(path).cloned()
    }

    pub(crate) fn is_over(&self, path: &str) -> bool {
        self.over.as_deref() == Some(path)
    }
}

/// Whether a drag passing over `file` reads what it takes: a file of the system that is
/// no archive or image Oxyde opens, and on Linux may be a program. Reading a file kept
/// by a cloud provider would download it.
pub(crate) fn may_take_files(file: &FileEntry) -> bool {
    !file.is_dir
        && !file.is_broken_link
        && !file.is_cloud_placeholder
        && file.archive_path.is_none()
        // Before the names: it settles most files, for each one a list draws.
        && (cfg!(target_os = "windows") || super::super::run_program::may_be_program(file))
        && oxyde_core::utils::portable_path::segments(&file.path).is_none()
        && file.archive_format().is_none()
        && !file.is_disk_image()
}

/// Files a program can be given: real ones, by their own path.
fn receivable(paths: &[String]) -> bool {
    !paths.is_empty()
        && paths.iter().all(|path| {
            Path::new(path).is_absolute()
                && !path.contains("://")
                && !crate::paths::is_network_place(path)
                && !oxyde_core::utils::archive::split_virtual_path(path)
                    .is_some_and(|(_, member)| !member.is_empty())
        })
}

impl ProgramDrop {
    /// Oxyde's own drag of `paths` starts at `start`.
    fn begin(&mut self, start: Point<Pixels>, paths: &[String]) {
        self.end();
        self.origin = paths
            .first()
            .and_then(|path| Path::new(path).parent())
            .map(|folder| (start, folder.to_path_buf()));
    }

    /// What the drag carries, and whether a program may take it now.
    fn carry(&mut self, paths: &Rc<Vec<String>>, allowed: bool) {
        if !Rc::ptr_eq(&self.carried, paths) {
            self.receivable = receivable(paths);
            self.carries = paths
                .iter()
                .map(|path| crate::paths::comparable(Path::new(path)).into_owned())
                .collect();
            self.carried = paths.clone();
        }
        self.allowed = allowed;
    }

    /// Ends the drag; true when a file was under its pointer.
    fn end(&mut self) -> bool {
        if self.carried.is_empty() && self.origin.is_none() && self.read.is_empty() {
            return false;
        }
        let shown = self.over.is_some();
        *self = Self {
            drag: self.drag + 1,
            probing: std::mem::take(&mut self.probing),
            ..Default::default()
        };
        shown
    }

    /// What the file at `path` does with this drag. It is never one of what it carries.
    fn takes(&self, path: &str) -> Option<&Rc<DropOnFile>> {
        let taken = self.read.get(path)?.as_ref()?.as_ref()?;
        if self
            .carries
            .contains(crate::paths::comparable(Path::new(path)).as_ref())
        {
            return None;
        }
        match &**taken {
            DropOnFile::Folder(_) => Some(taken),
            DropOnFile::Program(_) | DropOnFile::Shell => {
                (self.receivable && self.allowed).then_some(taken)
            }
        }
    }

    fn moved_enough(&self, path: &str, position: Point<Pixels>) -> bool {
        let Some((start, folder)) = &self.origin else {
            return true;
        };
        Path::new(path).parent() != Some(folder)
            || (position - *start).magnitude() >= f64::from(crate::scale::logical(MOVED))
    }

    /// The file under the pointer, when a release there would start it.
    fn program_over(&self) -> Option<&Over> {
        let over = self.over.as_ref()?;
        let program = !matches!(**self.takes(&over.path)?, DropOnFile::Folder(_));
        (program && self.moved_enough(&over.path, over.position)).then_some(over)
    }

    /// What the ghost and the highlight tell of the file under the pointer.
    fn shown(&self) -> Option<(String, bool)> {
        let over = self.over.as_ref()?;
        Some((over.path.clone(), self.program_over().is_some()))
    }
}

/// The place a probe of `path` can be kept waiting by: its folder, on a silent mount. A
/// shortcut may open a dead server, which holds up no other file of its folder.
fn probe_key(path: &str) -> String {
    let file = Path::new(path);
    let shortcut = cfg!(target_os = "windows")
        && file
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"));
    match file.parent() {
        Some(folder) if !shortcut => folder.to_string_lossy().into_owned(),
        _ => path.to_owned(),
    }
}

/// Painted after the lists: at a release, its listener runs once they have told which
/// program it happens on, and before any drop.
pub(crate) fn release_guard(app: Entity<OxydeApp>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    app.update(cx, |app, cx| app.hold_program_release(window, cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

impl OxydeApp {
    pub(crate) fn program_rows(&self) -> ProgramRows {
        let drop = &self.program_drop;
        let takes = drop
            .read
            .keys()
            .filter_map(|path| Some((path.clone(), drop.takes(path)?.clone())))
            .collect();
        let over = drop.over.as_ref().and_then(|over| {
            let taken = match &**drop.takes(&over.path)? {
                DropOnFile::Folder(_) => over.refused == Some(false),
                _ => drop.moved_enough(&over.path, over.position),
            };
            taken.then(|| over.path.clone())
        });
        ProgramRows {
            takes: Rc::new(takes),
            over,
        }
    }

    /// The name of the program a release would open the dragged files with.
    pub(crate) fn dragged_program(&self) -> Option<&str> {
        self.program_drop
            .program_over()
            .map(|over| over.name.as_str())
    }

    pub(crate) fn begin_program_drag(&mut self, start: Point<Pixels>, paths: &[String]) {
        self.program_drop.begin(start, paths);
    }

    pub(crate) fn end_program_drag(&mut self) -> bool {
        self.program_drop.end()
    }

    /// Another application's drag, its list converted once: its place and length tell it
    /// apart at the next moves.
    pub(crate) fn external_drag(&self, data: &ExternalPaths) -> ExternalDrag {
        let source = (data.paths().as_ptr() as usize, data.paths().len());
        let paths = if self.program_drop.source == Some(source) {
            self.program_drop.carried.clone()
        } else {
            super::external::paths(data)
        };
        ExternalDrag { source, paths }
    }

    pub(crate) fn external_drag_moved(&mut self, drag: ExternalDrag, cx: &mut Context<Self>) {
        self.drag_moved(&drag.paths, true, false, cx);
        self.program_drop.source = Some(drag.source);
    }

    /// A drag of `paths` moves to `position`, before the file under it sees it: that file
    /// alone says again that it is under the pointer.
    pub(crate) fn drag_moved(
        &mut self,
        paths: &Rc<Vec<String>>,
        external: bool,
        from_trash: bool,
        cx: &mut Context<Self>,
    ) {
        let asks = if external {
            self.external_drop.secondary || self.external_drop.virtual_files
        } else {
            self.drag_secondary
        };
        // A file chooser answers another application: nothing runs from it.
        let allowed = !asks && !from_trash && self.chooser.is_none();
        let shown = self.program_drop.shown();
        let drop = &mut self.program_drop;
        drop.carry(paths, allowed);
        drop.external = external;
        drop.released_on = None;
        drop.left = drop.over.take();
        // Once the file under the pointer, if any, has answered.
        let app = cx.entity();
        cx.defer(move |cx| {
            app.update(cx, |app, cx| {
                if app.program_drop.shown() != shown {
                    cx.notify();
                }
            });
        });
    }

    /// The pointer of the drag is on the file at `path`, shown as `name`. True when a
    /// release would start it.
    fn drag_over_file(
        &mut self,
        path: &str,
        name: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.program_drop.carried.is_empty() {
            return false;
        }
        let mut refused = self
            .program_drop
            .left
            .as_ref()
            .filter(|left| left.path == path)
            .and_then(|left| left.refused);
        if refused.is_none() {
            if let Some(DropOnFile::Folder(folder)) = self.program_drop.takes(path).map(|it| &**it)
            {
                refused = Some(self.refuses_drop_of(&self.program_drop.carried, folder));
            }
        }
        self.program_drop.over = Some(Over {
            path: path.to_owned(),
            name: name.to_owned(),
            position,
            refused,
        });
        if !self.program_drop.read.contains_key(path) {
            self.read_dropped_on(path.to_owned(), cx);
        }
        self.program_drop.program_over().is_some()
    }

    fn read_dropped_on(&mut self, path: String, cx: &mut Context<Self>) {
        let key = probe_key(&path);
        // One at a time: on a mount that does not answer, one thread waits, not one for
        // each file the pointer passes over.
        if !self.program_drop.probing.insert(key.clone()) {
            return;
        }
        self.program_drop.read.insert(path.clone(), None);
        let drag = self.program_drop.drag;
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let target = path.clone();
        std::thread::spawn(move || {
            let _ = sender.send(platform().drop_on_file(&target));
        });
        cx.spawn(async move |this, cx| {
            let taken = receiver.await.ok().flatten();
            let _ = this.update(cx, |this, cx| {
                this.program_drop.probing.remove(&key);
                if this.program_drop.drag == drag {
                    this.program_drop
                        .read
                        .insert(path, Some(taken.map(Rc::new)));
                    cx.notify();
                }
                // The file under the pointer may have waited for this one.
                let waiting = this
                    .program_drop
                    .over
                    .as_ref()
                    .map(|over| over.path.clone())
                    .filter(|over| !this.program_drop.read.contains_key(over));
                if let Some(over) = waiting {
                    this.read_dropped_on(over, cx);
                }
            });
        })
        .detach();
    }

    /// The drag named a program, and the release is not on it: a refresh or a scroll put
    /// something else under a still pointer. Nothing is done, least of all a move into
    /// the folder.
    fn hold_program_release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let released_on = self.program_drop.released_on.take();
        let elsewhere = self
            .program_drop
            .program_over()
            .is_some_and(|over| Some(&over.path) != released_on.as_ref());
        if elsewhere && cx.has_active_drag() {
            cx.stop_active_drag(window);
            self.finish_pointer_drag(cx);
            cx.notify();
        }
    }

    /// The release of the drag on the file at `path`, at `position`. It starts the program
    /// the drag named, and no other; true when it did.
    fn drop_on_program(
        &mut self,
        path: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let named = self
            .program_drop
            .program_over()
            .is_some_and(|over| over.path == path)
            && self.program_drop.moved_enough(path, position);
        let taker = self.program_drop.takes(path).cloned().filter(|_| named);
        let files = taker.is_some().then(|| self.program_drop.carried.to_vec());
        self.program_drop.over = None;
        cx.notify();
        let (Some(taker), Some(files)) = (taker, files) else {
            return false;
        };
        match &*taker {
            DropOnFile::Program(program) => {
                let window = self.reporting_window();
                self.ask_run_program(path.to_owned(), (**program).clone(), files, window, cx);
            }
            DropOnFile::Shell => self.hand_to_shell(path.to_owned(), files, cx),
            DropOnFile::Folder(_) => return false,
        }
        true
    }

    /// The system's own drop, on a thread of its own: it lasts as long as what it shows.
    fn hand_to_shell(&mut self, path: String, files: Vec<String>, cx: &mut Context<Self>) {
        self.pause_viewer_media_for_external_open(&path, cx);
        let (sender, receiver) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let _ = sender.send(platform().drop_on_shell_file(&path, &files));
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Err(error)) = receiver.await {
                let _ = this.update(cx, |this, cx| this.run_failed(&error, cx));
            }
        })
        .detach();
    }
}

pub(crate) trait ProgramDropExt: InteractiveElement + Sized {
    /// The name of a file in a list, or its card. What the file at `path` takes is read as
    /// a drag passes over it; `taken` is what was read, which makes it a target.
    fn program_drop(
        self,
        app: Entity<OxydeApp>,
        path: String,
        name: SharedString,
        taken: Option<Rc<DropOnFile>>,
    ) -> Self {
        // Only the file the pointer is really on: hit tested, so never one clipped, under
        // another or scrolled away.
        let element = self.on_mouse_move({
            let (app, path, name) = (app.clone(), path.clone(), name.clone());
            move |event, _, cx| {
                if !cx.has_active_drag() {
                    return;
                }
                app.update(cx, |app, cx| {
                    if app.drag_over_file(&path, &name, event.position, cx)
                        && app.program_drop.external
                    {
                        // The source keeps its files whatever the program does.
                        app.external_drop.effect = if app.external_drop.can_copy {
                            FileDropEffect::Copy
                        } else if app.external_drop.can_link {
                            FileDropEffect::Link
                        } else {
                            FileDropEffect::None
                        };
                    }
                });
            }
        });
        match taken.as_deref() {
            None => element,
            // As the folder's own row, by Oxyde's operations.
            Some(DropOnFile::Folder(folder)) => element
                .external_file_drop(app.clone(), folder.clone())
                .drag_over::<FileDragData>({
                    let (app, folder) = (app.clone(), folder.clone());
                    move |style, data, _, cx| {
                        app.update(cx, |app, cx| {
                            app.note_drag_target(&data.paths, &folder, cx);
                        });
                        style
                    }
                })
                .on_drop({
                    let folder = folder.clone();
                    move |data: &FileDragData, _, cx| {
                        let paths = data.paths.to_vec();
                        app.update(cx, |app, cx| {
                            app.execute_file_drop(paths, folder.clone(), cx);
                        });
                    }
                }),
            Some(DropOnFile::Program(_) | DropOnFile::Shell) => element
                .capture_any_mouse_up({
                    let (app, path) = (app.clone(), path.clone());
                    move |_, _, cx| {
                        app.update(cx, |app, _| {
                            app.program_drop.released_on = Some(path.clone())
                        });
                    }
                })
                .on_drop({
                    let (app, path) = (app.clone(), path.clone());
                    move |_: &FileDragData, window, cx| {
                        let position = window.mouse_position();
                        app.update(cx, |app, cx| app.drop_on_program(&path, position, cx));
                    }
                })
                .on_drop(move |_: &ExternalPaths, window, cx| {
                    let position = window.mouse_position();
                    app.update(cx, |app, cx| {
                        if app.external_drop.submitted {
                            return;
                        }
                        app.external_drop.submitted = true;
                        if !app.drop_on_program(&path, position, cx) {
                            app.external_drop.effect = FileDropEffect::None;
                        }
                    });
                }),
        }
    }
}
impl<T: InteractiveElement> ProgramDropExt for T {}

#[cfg(test)]
#[path = "tests/programs.rs"]
mod tests;
