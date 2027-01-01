//! Saving. One file: the name to save under, typed in the footer as in other file
//! choosers, its stem selected first; a file pressed in the list gives its name, and
//! what the name leads to decides: a folder opens, a file is replaced once confirmed, a
//! free name in an existing folder is chosen. Several files: the folder chosen holds
//! them under the application's names, those already there replaced once confirmed.
use super::ChooserForm;
use crate::components::input::{TextInput, TextInputOptions};
use crate::i18n::{I18nContext, Message};
use crate::platform::{FileChooserPurpose, FileTypeFilter, FileTypePattern};
use crate::scale::logical;
use crate::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;
use oxyde_core::utils::path_text;
use std::path::{Component, Path, PathBuf};

#[derive(Default)]
pub(super) struct Name {
    pub(super) input: Option<Entity<TextInput>>,
    invalid: bool,
    shake: u64,
    task: Option<Task<()>>,
}

/// What a path to save to holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Folder,
    /// A file, or a link, which saving would replace.
    File,
    /// Nothing, in a folder that exists.
    Free,
    /// Nothing, and no folder to hold it, or it cannot be read.
    Unreachable,
}

/// Reads what `path` holds, on the disk: run it off the UI thread.
pub(super) fn target(path: &Path) -> Target {
    // The entry itself first: a link alone is followed, and a free name costs one
    // request less, a round trip on a share.
    match std::fs::symlink_metadata(path) {
        Ok(entry) if entry.file_type().is_symlink() => match std::fs::metadata(path) {
            Ok(metadata) if metadata.is_dir() => Target::Folder,
            // A dangling link: saving would write where it points.
            _ => Target::File,
        },
        Ok(entry) if entry.is_dir() => Target::Folder,
        Ok(_) => Target::File,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && path.parent().is_some_and(Path::is_dir) =>
        {
            Target::Free
        }
        Err(_) => Target::Unreachable,
    }
}

/// The path `text` names, typed in `folder`: `~` is home, `.` and `..` are resolved
/// without following links, as the list would reach them.
pub(super) fn typed_path(text: &str, folder: &Path, home: Option<&Path>) -> PathBuf {
    let text = text.trim();
    let path = match (text.strip_prefix('~'), home) {
        (Some(rest), Some(home))
            if rest.is_empty() || rest.starts_with(std::path::is_separator) =>
        {
            home.join(rest.trim_start_matches(std::path::is_separator))
        }
        _ => folder.join(text),
    };
    // A Windows path starts at its drive or its share, which `..` does not leave.
    let mut resolved = if cfg!(target_os = "windows") {
        PathBuf::new()
    } else {
        PathBuf::from("/")
    };
    for component in path.components() {
        match component {
            Component::Normal(name) => resolved.push(name),
            Component::ParentDir => {
                resolved.pop();
            }
            // `D:` alone names the drive's root, not its process-wide current folder.
            Component::Prefix(_) if cfg!(target_os = "windows") => {
                resolved.push(component);
                resolved.push(Component::RootDir);
            }
            Component::RootDir if cfg!(target_os = "windows") => resolved.push(component),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    resolved
}

/// Where a name's stem ends, which the field selects first: before its last
/// extension, at its end when it has none or only starts with a dot.
pub(super) fn stem_end(name: &str) -> usize {
    match name.rfind('.') {
        Some(0) | None => name.len(),
        Some(dot) => dot,
    }
}

/// The extension a filter's first pattern names, as `*.txt` does: what a Windows
/// dialog gives a name saved under that filter.
fn pattern_extension(filter: &FileTypeFilter) -> Option<&str> {
    match filter.patterns.first()? {
        FileTypePattern::Glob(pattern) => pattern
            .strip_prefix("*.")
            .filter(|extension| !extension.is_empty() && !extension.contains(['*', '?', '[', '.'])),
        FileTypePattern::MimeType(_) => None,
    }
}

/// Whether `name` is one `filter` shows; only its plain `*.ext` patterns are told
/// apart, the others taking any name.
fn shown_by(name: &str, filter: &FileTypeFilter) -> bool {
    let name = name.to_lowercase();
    filter.patterns.iter().any(|pattern| match pattern {
        FileTypePattern::Glob(pattern) => match pattern.strip_prefix("*.") {
            Some(extension) if !extension.contains(['*', '?', '[']) => {
                name.ends_with(&format!(".{}", extension.to_lowercase()))
            }
            _ => true,
        },
        FileTypePattern::MimeType(_) => true,
    })
}

/// `path` given the extension of `filter` when its name is not one the filter shows,
/// as a Windows dialog asked for strict types does.
pub(super) fn strictly_typed(path: PathBuf, filter: &FileTypeFilter) -> PathBuf {
    let (Some(name), Some(extension)) = (
        path.file_name().and_then(|name| name.to_str()),
        pattern_extension(filter),
    ) else {
        return path;
    };
    if shown_by(name, filter) {
        return path;
    }
    let name = format!("{}.{extension}", name.trim_end_matches('.'));
    path.with_file_name(name)
}

/// Whether the file at `path` cannot be written: its attribute, its permissions or its
/// access rights refuse it. Reads the disk: run it off the UI thread.
#[cfg(target_os = "windows")]
fn read_only(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    // Opened for writing its data, shared with everyone, nothing written.
    const FILE_WRITE_DATA: u32 = 0x2;
    std::fs::OpenOptions::new()
        .access_mode(FILE_WRITE_DATA)
        .share_mode(0x7)
        .open(path)
        .is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied)
}

#[cfg(not(target_os = "windows"))]
fn read_only(path: &Path) -> bool {
    // Asked without opening it: a FIFO would block.
    rustix::fs::access(path, rustix::fs::Access::WRITE_OK).is_err_and(|error| {
        error == rustix::io::Errno::ACCESS
            || error == rustix::io::Errno::ROFS
            || error == rustix::io::Errno::PERM
    })
}

/// `path` with `extension`, when it is a free name without one; a folder typed to be
/// opened, or a file to be replaced, keeps its name.
fn extended(path: &Path, found: Target, extension: Option<&str>) -> Option<PathBuf> {
    let extension = extension?;
    if found != Target::Free || path.extension().is_some() {
        return None;
    }
    let mut name = path.file_name()?.to_owned();
    name.push(".");
    name.push(extension);
    Some(path.with_file_name(name))
}

/// Where saving at `path` leads and what is there, `extension` added to a free name
/// without one. Reads the disk: run it off the UI thread.
pub(super) fn resolved(path: PathBuf, extension: Option<&str>) -> (PathBuf, Target) {
    let found = target(&path);
    resolved_from(path, found, extension)
}

/// [`resolved`], `found` being what `path` already holds.
fn resolved_from(path: PathBuf, found: Target, extension: Option<&str>) -> (PathBuf, Target) {
    match extended(&path, found, extension) {
        Some(named) => {
            let found = target(&named);
            (named, found)
        }
        None => (path, found),
    }
}

impl ChooserForm {
    /// The extension a name typed without one takes, when the application leaves it
    /// to the dialog: the shown filter's, else the application's default.
    pub(super) fn save_extension(&self) -> Option<String> {
        let default = self.default_extension.as_deref()?;
        let shown = self
            .type_filter
            .and_then(|position| self.filters.get(position))
            .and_then(pattern_extension);
        Some(shown.unwrap_or(default).to_owned())
    }

    pub(super) fn saving(&self) -> bool {
        !matches!(self.purpose, FileChooserPurpose::Open)
    }

    /// The name field, holding `name` with its stem selected, and the keyboard.
    pub(super) fn open_name(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let (changed, entered, escaped) = (this.clone(), this.clone(), this);
        let stem = stem_end(&name);
        let input = cx.new(|cx| {
            TextInput::new(
                cx,
                cx.i18n().text(Message::FileChooserNamePlaceholder),
                name,
                move |_, _, cx| {
                    let _ = changed.update(cx, |this, cx| {
                        this.note_interaction(cx);
                        this.name.invalid = false;
                        this.name.task = None;
                        cx.notify();
                    });
                },
                // After the field's own update, which reading the name would collide with.
                move |window, cx| {
                    let entered = entered.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = entered.update(cx, |this, cx| this.save(window, cx));
                    });
                },
                move |window, cx| {
                    let _ = escaped.update(cx, |this, cx| this.finish(None, window, cx));
                },
                |_, _, _, _, _| {},
                TextInputOptions {
                    initial_selection: Some(0..stem),
                    ..Default::default()
                },
                window,
            )
        });
        let focus = input.read(cx).focus_handle.clone();
        self.name.input = Some(input);
        window.focus(&focus, cx);
        cx.on_next_frame(window, move |_, window, cx| window.focus(&focus, cx));
    }

    /// The name typed, without the spaces around it.
    pub(super) fn typed_name(&self, cx: &App) -> String {
        self.name
            .input
            .as_ref()
            .map(|input| input.read(cx).content().trim().to_owned())
            .unwrap_or_default()
    }

    fn set_name(&mut self, name: String, cx: &mut Context<Self>) {
        if let Some(input) = &self.name.input {
            input.update(cx, |input, cx| input.set_content(name, cx));
        }
        self.name.invalid = false;
        self.name.task = None;
    }

    /// A file reached in the list while saving one file gives its name, as in GTK.
    pub(super) fn take_name(&mut self, path: &str, cx: &mut Context<Self>) {
        if !matches!(self.purpose, FileChooserPurpose::Save { .. }) {
            return;
        }
        let name = path_text::decode(path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        if let Some(name) = name {
            self.set_name(name, cx);
        }
    }

    /// The button, or Enter in the name: saves under the name typed, relative to the
    /// folder open; without a name, opens the folder selected.
    pub(super) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.typed_name(cx);
        let browsed = self.browsed(cx);
        if text.is_empty() {
            if let Some(folder) = browsed.selected_folder() {
                self.show_folder(folder, cx);
            }
            return;
        }
        // Nothing is saved among servers and shares listed by address.
        if browsed.in_network() {
            self.name.invalid = true;
            self.name.shake = self.name.shake.wrapping_add(1);
            cx.notify();
            return;
        }
        let home = dirs::home_dir();
        let path = typed_path(&text, &path_text::decode(&browsed.folder), home.as_deref());
        let extension = self.save_extension();
        // What the application asks of the file: the shown filter's type, a writable one.
        let strict = self
            .type_filter
            .and_then(|position| self.filters.get(position))
            .filter(|_| self.extras.strict_types)
            .cloned();
        let refuse_read_only = self.extras.refuse_read_only;
        let folder = browsed.folder;
        self.name.task = Some(cx.spawn_in(window, async move |this, cx| {
            let (path, found, refused) = cx
                .background_spawn(async move {
                    let found = target(&path);
                    let (path, found) = match strict {
                        Some(filter) if found != Target::Folder => {
                            let typed = strictly_typed(path.clone(), &filter);
                            // Read once more only when the name changed.
                            if typed == path {
                                (path, found)
                            } else {
                                let found = target(&typed);
                                (typed, found)
                            }
                        }
                        _ => (path, found),
                    };
                    let (path, found) = resolved_from(path, found, extension.as_deref());
                    let refused = refuse_read_only && found == Target::File && read_only(&path);
                    (path, found, refused)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.name.task = None;
                // Left meanwhile: the name was meant for the folder then open.
                if this.browsed(cx).folder != folder {
                    return;
                }
                if refused || !this.save_at(path, found, window, cx) {
                    this.name.invalid = true;
                    this.name.shake = this.name.shake.wrapping_add(1);
                }
                cx.notify();
            });
        }));
    }

    /// Saves one file at `path`, which holds `found`: false when nothing can be saved there.
    pub(super) fn save_at(
        &mut self,
        path: PathBuf,
        found: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match found {
            Target::Folder => {
                // The name led to a folder: it opens, and the name is typed anew there.
                self.set_name(String::new(), cx);
                self.show_folder(path_text::encode(&path), cx);
            }
            Target::File if self.extras.no_overwrite_prompt => {
                self.finish(Some(vec![path]), window, cx)
            }
            Target::File => self.confirm_overwrite(vec![path.clone()], vec![path], window, cx),
            Target::Free => self.finish(Some(vec![path]), window, cx),
            Target::Unreachable => return false,
        }
        true
    }

    /// Saves the application's files in `folder`, asking first for those already there.
    pub(super) fn save_files(
        &mut self,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let FileChooserPurpose::SaveFiles { names } = &self.purpose else {
            return;
        };
        let targets: Vec<PathBuf> = names.iter().map(|name| folder.join(name)).collect();
        let browsed = self.browsed(cx).folder;
        self.name.task = Some(cx.spawn_in(window, async move |this, cx| {
            let checked = targets.clone();
            let existing = cx
                .background_spawn(async move {
                    checked
                        .into_iter()
                        .filter(|target| std::fs::symlink_metadata(target).is_ok())
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.name.task = None;
                // Left meanwhile: the files were meant for what was chosen there.
                if this.browsed(cx).folder != browsed {
                    return;
                }
                if existing.is_empty() || this.extras.no_overwrite_prompt {
                    this.finish(Some(targets), window, cx);
                } else {
                    this.confirm_overwrite(existing, targets, window, cx);
                }
            });
        }));
    }

    /// A path typed in the navigation bar, relative to the folder open, `~` and `..`
    /// understood: a folder opens, a file is chosen, unless folders are, or saved over
    /// once confirmed, and saving one file, a free name is chosen; anything else makes
    /// the bar refuse it.
    pub(super) fn submit_typed(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let home = dirs::home_dir();
        let folder = path_text::decode(&self.browsed(cx).folder);
        let path = typed_path(&text, &folder, home.as_deref());
        // Saving one file, a free name without extension takes one, as in the name field.
        let saving = matches!(self.purpose, FileChooserPurpose::Save { .. });
        let extension = saving.then(|| self.save_extension()).flatten();
        self.name.task = Some(cx.spawn_in(window, async move |this, cx| {
            let (path, found) = cx
                .background_spawn(async move { resolved(path, extension.as_deref()) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.name.task = None;
                let window_id = this.window_handle.window_id();
                let typed = |this: &Self, cx: &mut App, accepted: bool| {
                    let _ = this.owner.update(cx, |owner, cx| {
                        owner.end_chooser_typing(window_id, accepted, cx)
                    });
                };
                match found {
                    Target::Folder => {
                        typed(this, cx, true);
                        this.show_folder(path_text::encode(&path), cx);
                    }
                    Target::File | Target::Free if saving => {
                        typed(this, cx, true);
                        this.save_at(path, found, window, cx);
                    }
                    Target::File if !this.directory => {
                        typed(this, cx, true);
                        this.finish(Some(vec![path]), window, cx);
                    }
                    _ => typed(this, cx, false),
                }
            });
        }));
    }

    /// Back in the name once a replacement is declined.
    pub(super) fn refocus_name(&self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.name.input {
            Some(input) => window.focus(&input.read(cx).focus_handle.clone(), cx),
            None => window.focus(&self.entries, cx),
        }
    }

    /// The name's field, red and shaken when it leads nowhere, as the path edited in
    /// the navigation bar; the footer gives it its label.
    pub(super) fn render_name_field(&self, theme: OxydeTheme) -> Option<AnyElement> {
        let input = self.name.input.clone()?;
        let invalid = self.name.invalid;
        let field = div()
            .flex_1()
            .min_w(rems(10.0))
            .max_w(rems(40.0))
            .when(invalid, |field| {
                field
                    .border(rems(0.0625))
                    .border_color(theme.error)
                    .rounded_md()
            })
            .child(input);
        if !invalid {
            return Some(field.into_any_element());
        }
        Some(
            field
                .with_animation(
                    SharedString::from(format!("file-chooser-name-shake-{}", self.name.shake)),
                    Animation::new(std::time::Duration::from_millis(300)),
                    |field, delta| {
                        let amplitude = (1.0 - delta) * logical(8.0);
                        let offset = (delta * std::f32::consts::PI * 6.0).sin() * amplitude;
                        field.relative().left(px(offset))
                    },
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
#[path = "tests/save.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/location.rs"]
mod location_tests;
