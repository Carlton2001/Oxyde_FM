//! Create link (Linux) or Create shortcut (Windows), Paste as link and the links a drag
//! makes: created off the UI thread, named as Nautilus and Explorer name them, selected
//! and recorded for Undo.
use super::administered::AdministeredWork;
use super::{OxydeApp, ToastKind};
use crate::i18n::{FluentArgs, I18n, I18nContext, Language, Message};
use crate::platform::{platform, Administrator, AdministratorError, ProtectedChange};
use gpui::*;
use oxyde_core::utils::path_text;
use oxyde_fs::commands::administered::Place;
use oxyde_fs::models::transaction::NewLink;
use oxyde_fs::systems::link_history;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// One link to make: of `target`, in `folder`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LinkRequest {
    pub target: PathBuf,
    pub folder: PathBuf,
    /// The name of a drive, which its path does not give.
    pub label: Option<String>,
    /// The folder an administrator is asked about.
    pub place: Option<Place>,
}

/// What became of the links asked for.
#[derive(Default)]
pub(crate) struct Linked {
    pub made: Vec<NewLink>,
    /// The first reason why one was not made.
    pub failure: Option<String>,
    /// Those the user's rights refused, where an administrator can make them.
    pub refused: Vec<LinkRequest>,
    /// Why the first of them was, to tell if nobody is asked for one.
    pub refusal: Option<String>,
}

/// A Linux link and a Windows shortcut have words of their own.
pub(crate) fn per_system(link: Message, shortcut: Message) -> Message {
    if cfg!(target_os = "windows") {
        shortcut
    } else {
        link
    }
}

/// Whether `path` names a place a link can point to, or be made in: not the trash nor what it
/// holds, a search, a server nor a phone. Items of an archive are refused when the link is
/// made.
pub(crate) fn linkable(path: &str) -> bool {
    Path::new(path).is_absolute()
        && !path.starts_with("trash:")
        && !path.starts_with("search://")
        && !crate::paths::is_network_place(path)
        && !platform().is_portable_path(path)
        && !platform().in_trash(Path::new(path))
}

pub(crate) fn all_linkable(paths: &[String]) -> bool {
    paths.iter().all(|path| linkable(path))
}

/// The longest name a file system takes, in the units it counts.
const NAME_LIMIT: usize = 255;

#[cfg(windows)]
fn units(text: &OsStr) -> usize {
    std::os::windows::ffi::OsStrExt::encode_wide(text).count()
}

#[cfg(not(windows))]
fn units(text: &OsStr) -> usize {
    text.len()
}

/// The first `limit` units of `text`, no character cut.
#[cfg(windows)]
fn start_of(text: &OsStr, limit: usize) -> OsString {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let wide: Vec<u16> = text.encode_wide().collect();
    let mut end = limit.min(wide.len());
    if end > 0 && end < wide.len() && (0xDC00..0xE000).contains(&wide[end]) {
        end -= 1;
    }
    OsString::from_wide(&wide[..end])
}

#[cfg(not(windows))]
fn start_of(text: &OsStr, limit: usize) -> OsString {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let bytes = text.as_bytes();
    let mut end = limit.min(bytes.len());
    while end > 0 && end < bytes.len() && bytes[end] & 0xC0 == 0x80 {
        end -= 1;
    }
    OsString::from_vec(bytes[..end].to_vec())
}

/// `name` between `before` and `after`, shortened before its extension when the whole would
/// be too long for a file name.
fn fitted(before: &str, name: &OsStr, after: &str) -> OsString {
    let around = units(OsStr::new(before)) + units(OsStr::new(after));
    let room = NAME_LIMIT.saturating_sub(around);
    let mut whole = OsString::from(before);
    if units(name) <= room {
        whole.push(name);
    } else {
        let extension = Path::new(name)
            .extension()
            .filter(|extension| units(extension) < room / 2);
        match (extension, Path::new(name).file_stem()) {
            (Some(extension), Some(stem)) => {
                whole.push(start_of(stem, room - units(extension) - 1));
                whole.push(".");
                whole.push(extension);
            }
            _ => whole.push(start_of(name, room)),
        }
    }
    whole.push(after);
    whole
}

/// The words of `message` before and after the name it takes.
fn around_name(i18n: &I18n, message: Message, number: Option<usize>) -> (String, String) {
    const PLACE: char = '\u{E000}';
    let mut args = FluentArgs::new();
    args.set("name", PLACE.to_string());
    if let Some(number) = number {
        args.set("number", number);
    }
    let text = i18n
        .text_with_args(message, &args)
        .replace(['\u{2068}', '\u{2069}'], "");
    let (before, after) = text.split_once(PLACE).unwrap_or((&text, ""));
    (before.to_owned(), after.to_owned())
}

/// The name a link takes after: the item's own, a drive's or a share's.
fn target_name(request: &LinkRequest) -> OsString {
    if let Some(label) = &request.label {
        let clean = |unit: char| match unit {
            '\\' | '/' | '*' | '?' | '"' | '<' | '>' | '|' => Some('_'),
            ':' => None,
            unit => Some(unit),
        };
        return label.chars().filter_map(clean).collect::<String>().into();
    }
    if let Some(name) = request.target.file_name() {
        return name.to_owned();
    }
    // A share has no name of its own for the standard library: as Explorer, share (server).
    let text = request.target.to_string_lossy();
    let mut parts = text.split(['\\', '/']).filter(|part| !part.is_empty());
    match (parts.next(), parts.next()) {
        (Some(server), Some(share)) => format!("{share} ({server})").into(),
        _ => "link".into(),
    }
}

/// Explorer's names: « name - Shortcut.lnk », then numbered from the second on. A shortcut
/// to a shortcut is a copy of it, under its own name where that is free.
fn shortcut_name(
    name: &OsStr,
    copied: bool,
    beside: bool,
    counter: usize,
    i18n: &I18n,
) -> OsString {
    if copied {
        let stem = Path::new(name).file_stem().unwrap_or(name);
        let number = counter + if beside { 2 } else { 1 };
        return match number {
            1 => fitted("", stem, ".lnk"),
            number => fitted("", stem, &format!(" ({number}).lnk")),
        };
    }
    let (before, after) = match counter {
        0 => around_name(i18n, Message::ShortcutName, None),
        counter => around_name(i18n, Message::ShortcutNameNumbered, Some(counter + 1)),
    };
    fitted(&before, name, &format!("{after}.lnk"))
}

/// Nautilus's names: beside the item « Link to name », then numbered; elsewhere the item's
/// own name first.
fn symbolic_name(name: &OsStr, beside: bool, counter: usize, i18n: &I18n) -> OsString {
    let number = counter + usize::from(beside);
    let (before, after) = match number {
        0 => return fitted("", name, ""),
        1 => around_name(i18n, Message::LinkName, None),
        number => around_name(i18n, Message::LinkNameNumbered, Some(number)),
    };
    fitted(&before, name, &after)
}

/// The change creating a link asks of a folder.
fn addition(folder: &Path) -> ProtectedChange<'_> {
    if cfg!(target_os = "windows") {
        ProtectedChange::AddFile { folder }
    } else {
        ProtectedChange::AddLink { folder }
    }
}

/// Makes the links, with the user's rights or as `side`. Blocking.
pub(super) fn make(
    requests: &[LinkRequest],
    language: Language,
    side: Option<&dyn Administrator>,
) -> Result<Linked, AdministratorError> {
    let i18n = I18n::for_language(language);
    let reach = |change: ProtectedChange<'_>| platform().administrator_reach(change);
    let mut linked = Linked::default();
    for request in requests {
        let name = target_name(request);
        let beside = request.target.parent() == Some(&*request.folder);
        let shortcut = |extension: &OsStr| extension.eq_ignore_ascii_case("lnk");
        let copied = cfg!(target_os = "windows")
            && request.target.extension().is_some_and(shortcut)
            && request.target.is_file();
        let mut names = (0..).map(|counter| {
            if cfg!(target_os = "windows") {
                shortcut_name(&name, copied, beside, counter, &i18n)
            } else {
                symbolic_name(&name, beside, counter, &i18n)
            }
        });
        let administrator = side.map(|side| (side, &reach as &dyn Fn(ProtectedChange<'_>) -> bool));
        let place = request.place.as_ref().map(Place::held).transpose();
        let made = place.map_err(AdministratorError::from).and_then(|_held| {
            let (target, folder) = (&request.target, &request.folder);
            link_history::create(target, folder, &mut names, administrator)
        });
        match made {
            Ok(link) => linked.made.push(link),
            Err(AdministratorError::Failed(error))
                if side.is_none()
                    && error.kind() == std::io::ErrorKind::PermissionDenied
                    && reach(addition(&request.folder)) =>
            {
                linked.refused.push(LinkRequest {
                    place: Place::new(&request.folder).ok(),
                    ..request.clone()
                });
                linked.refusal.get_or_insert(error.to_string());
            }
            Err(AdministratorError::Failed(error)) => {
                let detail = if error.kind() == std::io::ErrorKind::Unsupported
                    && error.get_ref().is_none()
                {
                    i18n.text(Message::LinkImpossible).to_string()
                } else {
                    error.to_string()
                };
                linked.failure.get_or_insert(detail);
            }
            // The administrator is gone, or gave up: nothing else is asked of them.
            Err(error) if linked.made.is_empty() => return Err(error),
            Err(error) => {
                linked.failure.get_or_insert(error.to_string());
                break;
            }
        }
    }
    Ok(linked)
}

impl OxydeApp {
    /// The name a drive root takes, which its path does not give.
    fn drive_label_of(&self, target: &Path, cx: &App) -> Option<String> {
        if target.parent().is_some() {
            return None;
        }
        self.places
            .drives
            .iter()
            .find(|drive| crate::paths::paths_match(&drive.path, &target.to_string_lossy()))
            .map(|drive| crate::format::drive_name(drive, cx))
    }

    fn link_request(&self, path: &str, folder: Option<&str>, cx: &App) -> Option<LinkRequest> {
        let target = path_text::decode(path);
        let folder = match folder {
            Some(folder) => path_text::decode(folder),
            None => target.parent()?.to_path_buf(),
        };
        Some(LinkRequest {
            label: self.drive_label_of(&target, cx),
            target,
            folder,
            place: None,
        })
    }

    /// Create link or Create shortcut: beside each of `paths`.
    pub(crate) fn create_links_beside(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let requests: Vec<_> = paths
            .iter()
            .filter(|path| linkable(path))
            .filter_map(|path| self.link_request(path, None, cx))
            .collect();
        self.create_links(requests, false, cx);
    }

    /// The shortcut of a drive, on the Desktop. It is told, as the Desktop may not show.
    pub(crate) fn create_desktop_shortcut(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(desktop) = dirs::desktop_dir() else {
            let detail = cx.i18n().text(Message::LinkImpossible).to_string();
            return self.link_failed(detail, cx);
        };
        let request = self.link_request(path, Some(&path_text::encode(&desktop)), cx);
        self.create_links(request.into_iter().collect(), true, cx);
    }

    /// The key of Create link: what is selected, where the pane lets something be created.
    pub(crate) fn create_links_of_selection(&mut self, cx: &mut Context<Self>) {
        let pane_id = self.state.active_pane_id.clone();
        let Some(tab) = self.state.find_pane(&pane_id).map(|pane| pane.active_tab()) else {
            return;
        };
        // The entries of the Trash carry the paths where they are held.
        if tab.path.starts_with("trash:") {
            return;
        }
        let results = tab.path.starts_with("search://");
        if !results && (tab.archive_root.is_some() || self.refuses_changes(&pane_id, &tab.path)) {
            return;
        }
        let paths = tab.actionable_selection();
        self.create_links_beside(paths, cx);
    }

    /// The row of an item's menu: for the selection, as the key takes it, when the item is
    /// part of it.
    pub(crate) fn create_links_of_clicked(&mut self, clicked: &str, cx: &mut Context<Self>) {
        if self.context_action_paths(clicked).len() > 1 {
            self.create_links_of_selection(cx);
        } else {
            self.create_links_beside(vec![clicked.to_owned()], cx);
        }
    }

    /// Links to `paths` in `folder`: a paste or a drop.
    pub(crate) fn create_links_into(
        &mut self,
        paths: Vec<String>,
        folder: String,
        cx: &mut Context<Self>,
    ) {
        if !linkable(&folder) || !paths.iter().all(|path| linkable(path)) {
            let detail = cx.i18n().text(Message::LinkImpossible).to_string();
            self.toast(ToastKind::Error, Message::ToastFailed, detail, 0, cx);
            return;
        }
        let requests: Vec<_> = paths
            .iter()
            .filter_map(|path| self.link_request(path, Some(&folder), cx))
            .collect();
        self.create_links(requests, false, cx);
    }

    /// What the clipboard gave Paste as link. No path though files are offered: only the
    /// system can paste those (a ZIP folder, Outlook), and it makes no link of them.
    pub(super) fn link_pasted(
        &mut self,
        paths: Vec<String>,
        folder: String,
        cx: &mut Context<Self>,
    ) {
        if !paths.is_empty() {
            self.create_links_into(paths, folder, cx);
        } else if self.clipboard_has_files {
            let detail = cx.i18n().text(Message::LinkImpossible).to_string();
            self.link_failed(detail, cx);
        }
    }

    /// `told`: what is made is named in a notice.
    fn create_links(&mut self, requests: Vec<LinkRequest>, told: bool, cx: &mut Context<Self>) {
        if requests.is_empty() {
            return;
        }
        let language = cx.i18n().language();
        let selection = self.track_links(&requests);
        let origin = self.reporting_window();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let linked =
                    tokio::task::spawn_blocking(move || make(&requests, language, None)).await;
                handle.update(&mut cx, |this, cx| {
                    this.reporting_from(origin, |this| match linked {
                        Ok(Ok(mut linked)) => {
                            let refused = std::mem::take(&mut linked.refused);
                            let ask = !refused.is_empty() && this.offers_administrator();
                            let refusal = linked.refusal.take().filter(|_| !ask);
                            linked.failure = linked.failure.take().or(refusal);
                            if let Some(made) = linked.made.first().filter(|_| told) {
                                let name = made.path.file_name().unwrap_or_default();
                                let name = name.to_string_lossy().into_owned();
                                let message = Message::OpNewShortcut;
                                this.toast(ToastKind::Success, message, name, 0, cx);
                            }
                            this.finish_links(linked, selection, cx);
                            if ask {
                                let work = AdministeredWork::Link { requests: refused };
                                this.ask_administrator(work, origin, cx);
                            }
                        }
                        // With the user's rights every failure is one of the links'.
                        Ok(Err(error)) => this.link_failed(error.to_string(), cx),
                        Err(error) => this.link_failed(error.to_string(), cx),
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Notes the tabs showing the folders the links go to, to select them there.
    pub(super) fn track_links(&mut self, requests: &[LinkRequest]) -> LinkSelection {
        let mut folders: Vec<&Path> = requests.iter().map(|request| &*request.folder).collect();
        folders.sort_unstable();
        folders.dedup();
        let group = self.track_created_items(&folders, folders.len(), true);
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let action = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let operations = folders
            .into_iter()
            .enumerate()
            .map(|(index, folder)| {
                let operation = format!("link-{action}-{index}");
                self.bind_created_items(group, &operation, folder);
                (operation, folder.to_path_buf())
            })
            .collect();
        LinkSelection(operations)
    }

    /// Selects what was made, records it for Undo and tells what was not made.
    pub(super) fn finish_links(
        &mut self,
        linked: Linked,
        selection: LinkSelection,
        cx: &mut Context<Self>,
    ) {
        for (operation, folder) in selection.0 {
            let created = linked
                .made
                .iter()
                .filter(|link| link.path.parent() == Some(&*folder))
                .map(|link| link.path.clone())
                .collect();
            self.created_items_ended(&operation, created, cx);
        }
        if !linked.made.is_empty() {
            self.history.push(link_history::transaction(linked.made));
            self.refresh_all_tabs(cx);
            self.refresh_sidebars();
            self.reconcile_watchers(cx);
        }
        if let Some(detail) = linked.failure {
            self.link_failed(detail, cx);
        }
    }

    fn link_failed(&mut self, detail: String, cx: &mut Context<Self>) {
        self.toast(ToastKind::Error, Message::ToastFailed, detail, 0, cx);
    }
}

/// The folders whose tabs select the new links, each under the name of its operation.
pub(crate) struct LinkSelection(Vec<(String, PathBuf)>);

#[cfg(test)]
#[path = "new_link/tests/actions.rs"]
mod action_tests;
#[cfg(test)]
#[path = "new_link/tests/names.rs"]
mod tests;
