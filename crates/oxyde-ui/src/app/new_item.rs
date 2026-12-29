//! New folder, New file and the documents of the New menu: created off the UI thread under the
//! first free name, then named in place.
use super::{OxydeApp, ToastKind};
use crate::i18n::{FluentArgs, I18n, I18nContext, Language, Message};
use crate::platform::{Administrator, AdministratorError, ProtectedChange};
use gpui::*;
use oxyde_fs::commands::administered;
use oxyde_fs::models::transaction::{
    HistoryFileIdentity, Transaction, TransactionDetails, TransactionType,
};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(crate) enum NewItem {
    Folder,
    EmptyFile,
    #[cfg(target_os = "windows")]
    Template(std::sync::Arc<crate::platform::ShellNewTemplate>),
    /// A template copied as `name` (Linux).
    #[cfg(not(target_os = "windows"))]
    Document {
        template: std::sync::Arc<Path>,
        name: std::sync::Arc<str>,
    },
}

/// An item just created.
pub(super) struct Created {
    path: PathBuf,
    identity: Option<HistoryFileIdentity>,
    /// Undo removes the folder: neither in an archive nor on a phone.
    undoable: bool,
}

impl NewItem {
    pub(crate) fn is_dir(&self) -> bool {
        matches!(self, Self::Folder)
    }

    fn change<'a>(&self, folder: &'a Path) -> ProtectedChange<'a> {
        if self.is_dir() {
            ProtectedChange::AddFolder { folder }
        } else {
            ProtectedChange::AddFile { folder }
        }
    }

    /// Oxyde's own names, numbered from the second on.
    fn name(&self, counter: usize, i18n: &I18n) -> String {
        let (plain, numbered) = if self.is_dir() {
            (Message::NewFolderName, Message::NewFolderNumbered)
        } else {
            (Message::NewFileName, Message::NewFileNumbered)
        };
        if counter == 0 {
            return i18n.text(plain).to_string();
        }
        let mut args = FluentArgs::new();
        args.set("number", counter);
        without_isolates(i18n.text_with_args(numbered, &args))
    }

    /// None when the folder goes into an archive, which an operation rebuilds.
    fn create(&self, folder: &str, i18n: &I18n) -> std::io::Result<Option<Created>> {
        let path = Path::new(folder);
        let in_archive = oxyde_core::utils::archive::resolve_virtual_path(path).is_some();
        let name = |counter: usize| self.name(counter, i18n);
        match self {
            #[cfg(target_os = "windows")]
            Self::Template(template) => {
                if in_archive {
                    return Err(std::io::ErrorKind::InvalidInput.into());
                }
                // As Explorer: the registration's own name, or New and the type.
                let base = template.item_name.clone().unwrap_or_else(|| {
                    let mut args = FluentArgs::new();
                    args.set("type", template.label.as_str());
                    without_isolates(i18n.text_with_args(Message::NewTemplateName, &args))
                });
                let platform = crate::platform::platform();
                match platform.create_shell_new_file(
                    path,
                    template,
                    &mut (0..).map(|counter| numbered(&base, "", counter, i18n)),
                ) {
                    // A type name unfit for a file name falls back to Oxyde's.
                    Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
                        platform.create_shell_new_file(path, template, &mut (0..).map(name))
                    }
                    result => result,
                }
                .map(Created::file)
            }
            #[cfg(not(target_os = "windows"))]
            Self::Document {
                template,
                name: document,
            } => {
                if in_archive {
                    return Err(std::io::ErrorKind::InvalidInput.into());
                }
                // The template's name, numbered before its extension.
                let (stem, extension) = split(document);
                let platform = crate::platform::platform();
                match platform.create_from_document_template(
                    path,
                    template,
                    &mut (0..).map(|counter| numbered(&stem, &extension, counter, i18n)),
                ) {
                    // A name the file system refuses falls back to Oxyde's.
                    Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => platform
                        .create_from_document_template(
                            path,
                            template,
                            &mut (0..).map(|counter| format!("{}{extension}", name(counter))),
                        ),
                    result => result,
                }
                .map(Created::file)
            }
            Self::Folder | Self::EmptyFile => {
                if crate::platform::platform().is_portable_path(folder) {
                    return oxyde_fs::commands::portable::create(
                        folder,
                        self.is_dir(),
                        (0..).map(name),
                    )
                    // Nothing on a phone proves later that it is that folder: no
                    // identity, and no history.
                    .map(|path| Created::file(path.into()))
                    .map_err(std::io::Error::other);
                }
                if self.is_dir() && in_archive {
                    // The archive is rebuilt: an operation of its own, which can be cancelled.
                    return Ok(None);
                }
                for counter in 0.. {
                    let path = path.join(name(counter));
                    let created = if self.is_dir() {
                        oxyde_archive::commands::io::create_local_folder(&path)
                    } else {
                        // Archives only receive folders from here.
                        oxyde_archive::commands::io::create_local_file(&path).map(|()| None)
                    };
                    match created {
                        Ok(identity) => {
                            return Ok(Some(Created {
                                path,
                                identity,
                                undoable: self.is_dir(),
                            }))
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(error) => return Err(error),
                    }
                }
                unreachable!()
            }
        }
    }

    /// The same names and contents, `side` creating the item.
    pub(super) fn create_as_administrator(
        &self,
        folder: &Path,
        language: Language,
        side: &dyn Administrator,
    ) -> Result<Created, AdministratorError> {
        let i18n = I18n::for_language(language);
        let mut names = (0..).map(|counter| self.name(counter, &i18n));
        match self {
            Self::Folder => {
                administered::create_folder(side, folder, &mut names).map(|(path, identity)| {
                    Created {
                        path,
                        identity,
                        undoable: true,
                    }
                })
            }
            Self::EmptyFile => {
                administered::create_file(side, folder, None, &mut names).map(Created::file_made)
            }
            // The document is made beside, with the user's rights, then copied under its name.
            _ => {
                let beside = tempfile::tempdir()?;
                let made = self
                    .create(&beside.path().to_string_lossy(), &i18n)?
                    .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
                let name = made.path.file_name().unwrap_or_default();
                let (stem, extension) = split(&name.to_string_lossy());
                let mut names = (0..).map(|counter| numbered(&stem, &extension, counter, &i18n));
                administered::create_file(side, folder, Some(&made.path), &mut names)
                    .map(Created::file_made)
            }
        }
    }
}

impl Created {
    fn file(path: PathBuf) -> Option<Self> {
        Some(Self::file_made(path))
    }

    fn file_made(path: PathBuf) -> Self {
        Self {
            path,
            identity: None,
            undoable: false,
        }
    }
}

fn without_isolates(text: impl AsRef<str>) -> String {
    text.as_ref().replace(['\u{2068}', '\u{2069}'], "")
}

/// A file's name around its extension, the dot with the latter.
fn split(name: &str) -> (String, String) {
    let name = Path::new(name);
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let extension = name
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()));
    (stem.into_owned(), extension.unwrap_or_default())
}

fn numbered(stem: &str, extension: &str, counter: usize, i18n: &I18n) -> String {
    if counter == 0 {
        return format!("{stem}{extension}");
    }
    let mut args = FluentArgs::new();
    args.set("name", stem);
    args.set("number", counter);
    let numbered = without_isolates(i18n.text_with_args(Message::NewItemNumbered, &args));
    format!("{numbered}{extension}")
}

impl OxydeApp {
    pub fn create_new_folder(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        self.create_new_item(pane_id, NewItem::Folder, cx);
    }

    /// Creates an empty file without extension, then starts renaming it.
    pub fn create_new_file(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        self.create_new_item(pane_id, NewItem::EmptyFile, cx);
    }

    #[cfg(target_os = "windows")]
    pub(super) fn create_new_template(
        &mut self,
        pane_id: &str,
        template: std::sync::Arc<crate::platform::ShellNewTemplate>,
        cx: &mut Context<Self>,
    ) {
        self.create_new_item(pane_id, NewItem::Template(template), cx);
    }

    #[cfg(not(target_os = "windows"))]
    pub(super) fn create_new_document(
        &mut self,
        pane_id: &str,
        template: std::sync::Arc<Path>,
        name: std::sync::Arc<str>,
        cx: &mut Context<Self>,
    ) {
        self.create_new_item(pane_id, NewItem::Document { template, name }, cx);
    }

    fn create_new_item(&mut self, pane_id: &str, item: NewItem, cx: &mut Context<Self>) {
        let Some(pane) = self.state.layout.find_pane(pane_id) else {
            return;
        };
        let folder = pane.active_tab().path.clone();
        if folder.starts_with("search://")
            || Self::location_is_virtual(&folder)
            || self.refuses_changes(pane_id, &folder)
        {
            return;
        }
        let language = cx.i18n().language();
        let tab_id = pane.active_tab().id.clone();
        let origin = self.reporting_window();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let created = tokio::task::spawn_blocking({
                    let (folder, item) = (folder.clone(), item.clone());
                    move || {
                        item.create(&folder, &I18n::for_language(language))
                            .map_err(|error| {
                                let reach = error.kind() == std::io::ErrorKind::PermissionDenied
                                    && crate::platform::platform()
                                        .administrator_reach(item.change(Path::new(&folder)));
                                (error, reach)
                            })
                    }
                })
                .await;
                handle.update(&mut cx, |this, cx| match created {
                    Ok(Ok(None)) => this.queue_archive_folder(tab_id, folder, cx),
                    Ok(Ok(Some(created))) => {
                        this.show_created_item(tab_id, folder, item.is_dir(), created, cx);
                    }
                    Ok(Err((_, true))) if this.offers_administrator() => {
                        let work = super::administered::AdministeredWork::Create {
                            tab_id,
                            folder,
                            item,
                        };
                        this.ask_administrator(work, origin, cx);
                    }
                    Ok(Err((error, _))) => {
                        let detail = error.to_string();
                        if !this.archive_recovery_notice(&detail, cx) {
                            this.toast(ToastKind::Error, Message::ToastFailed, detail, 0, cx);
                        }
                    }
                    Err(error) => this.toast(
                        ToastKind::Error,
                        Message::ToastFailed,
                        error.to_string(),
                        0,
                        cx,
                    ),
                });
            }
        })
        .detach();
    }

    /// Shows the item in the tab it was created from, its name being edited, and lets Undo
    /// remove a folder again. Returns its path.
    pub(super) fn show_created_item(
        &mut self,
        tab_id: String,
        folder: String,
        is_dir: bool,
        created: Created,
        cx: &mut Context<Self>,
    ) -> String {
        let path = created.path.to_string_lossy().into_owned();
        self.queue_created_item_rename(tab_id, path.clone(), is_dir, cx);
        if created.undoable {
            self.history
                .push(new_folder_transaction(&path, created.identity, folder));
        }
        self.refresh_all_tabs(cx);
        self.refresh_sidebars();
        self.reconcile_watchers(cx);
        cx.notify();
        path
    }
}

/// The history entry of a folder created empty, which Undo removes again.
fn new_folder_transaction(
    path: &str,
    identity: Option<HistoryFileIdentity>,
    folder: String,
) -> Transaction {
    Transaction::new(
        TransactionType::NewFolder,
        TransactionDetails {
            new_folder_identity: identity,
            paths: vec![path.to_owned()],
            target_dir: Some(folder),
            ..Default::default()
        },
    )
}

#[cfg(test)]
#[path = "new_item/tests/names.rs"]
mod tests;
