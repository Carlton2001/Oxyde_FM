//! Opening a program. Linux's `xdg-open` runs none, so Oxyde asks before running one,
//! as Nautilus does; Windows runs its programs by opening them and nothing changes there.
use super::*;
use crate::components::dropdown::{DropdownItem, IconName};
use crate::date_groups::FileFamily;
use crate::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::platform::{undisguised, Program, ProgramKind, ProgramTerminal, RunError};
use oxyde_platform_api::models::FileEntry;
use std::ffi::OsString;

/// The file a menu's row was for, as it was then.
pub(crate) type MenuFile = (String, u64, Option<u32>);

/// The question shown about a program being opened.
pub(crate) struct RunProgramPrompt {
    pub(super) id: u64,
    pub(crate) path: String,
    pub(crate) program: Program,
    /// The files dropped on it, which it receives.
    pub(crate) files: Vec<String>,
    /// The main window it was opened from.
    pub(super) window: Option<WindowId>,
    pub(crate) cancel: FocusHandle,
    pub(crate) show: FocusHandle,
    pub(crate) terminal: FocusHandle,
    pub(crate) run: FocusHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunAnswer {
    Cancel,
    /// Display its text.
    Show,
    Run,
    Terminal,
}

/// Whether « Run as a program » runs `program` without a question, and then in a terminal,
/// as Nautilus does for scripts. A desktop entry is asked about, its name being able to lie.
fn runs_directly(program: &Program) -> Option<bool> {
    if program.blocked.is_some() || program.needs_permission {
        return None;
    }
    match program.kind {
        ProgramKind::Script => Some(true),
        ProgramKind::Binary | ProgramKind::AppImage => Some(false),
        ProgramKind::DesktopEntry => None,
    }
}

/// How several items opened together are dealt with: none is run.
#[derive(Debug, Default, PartialEq, Eq)]
struct Together {
    open: Vec<String>,
    /// Scripts and desktop entries, shown as the text they are.
    show: Vec<(String, Program)>,
    left_out: usize,
}

/// `programs` tells what each of `paths` is, in their order.
fn sorted_together(paths: Vec<String>, programs: Vec<Option<Program>>) -> Together {
    let mut together = Together::default();
    for (path, program) in paths.into_iter().zip(programs) {
        match program {
            None => together.open.push(path),
            Some(program) if program.is_text() => together.show.push((path, program)),
            Some(_) => together.left_out += 1,
        }
    }
    together
}

/// Whether the menu of `file` gets « Run as a program »: what its name and permissions tell
/// without reading it, which opening the menu cannot wait for.
pub(super) fn may_be_program(file: &FileEntry) -> bool {
    let path = oxyde_core::utils::path_text::decode(&file.path);
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    if file.is_dir || file.is_broken_link || file.archive_path.is_some() {
        return false;
    }
    if matches!(
        extension.as_deref(),
        Some("desktop" | "appimage" | "sh" | "bash" | "zsh" | "fish" | "py" | "pl" | "rb" | "run")
    ) {
        return true;
    }
    // Every file has the permission on some volumes: a photo stays a photo there.
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let family = FileFamily::for_file(&FileEntry {
        name: name.into_owned(),
        ..Default::default()
    });
    file.mode.is_some_and(|mode| mode & 0o111 != 0)
        && !matches!(
            family,
            FileFamily::Archives
                | FileFamily::DiskImages
                | FileFamily::Documents
                | FileFamily::Images
                | FileFamily::Video
                | FileFamily::Audio
        )
}

/// The command as a shell would read it: each argument whole, and nothing hidden.
pub(crate) fn shown_command(arguments: &[OsString]) -> String {
    let quoted: Vec<String> = arguments
        .iter()
        .map(|argument| {
            let argument = argument.to_string_lossy();
            let plain = |c: char| c.is_alphanumeric() || "-_./=:,@%+".contains(c);
            if !argument.is_empty() && argument.chars().all(plain) {
                argument.into_owned()
            } else {
                format!("'{}'", argument.replace('\'', "'\\''"))
            }
        })
        .collect();
    undisguised(&quoted.join(" "))
}

pub(crate) fn run_error_text(error: &RunError, i18n: &I18n) -> String {
    let named = |message, value: &str| {
        let mut args = FluentArgs::new();
        args.set("value", undisguised(value));
        i18n.text_with_args(message, &args).to_string()
    };
    let message = match error {
        RunError::Changed => Message::RunProgramChanged,
        RunError::NotAllowed => Message::RunProgramNotAllowed,
        RunError::PermissionNotKept => Message::RunProgramPermissionLost,
        RunError::MissingInterpreter(name) => {
            return named(Message::RunProgramInterpreter, name);
        }
        RunError::WindowsLineEndings => Message::RunProgramLineEndings,
        RunError::WrongFormat => Message::RunProgramFormat,
        RunError::MissingFuse => Message::RunProgramFuse,
        RunError::NoTerminal => Message::RunProgramNoTerminal,
        RunError::MissingProgram(name) => return named(Message::RunProgramMissing, name),
        RunError::NoViewer => Message::RunProgramNoViewer,
        RunError::UnsafeName(name) => return named(Message::RunProgramUnsafeName, name),
        RunError::Other(text) => return text.clone(),
    };
    i18n.text(message).to_string()
}

impl OxydeApp {
    /// Opens the file at `path`: a program is asked about, anything else opens as it did.
    pub(super) fn open_file_or_program(&mut self, path: String, cx: &mut Context<Self>) {
        if !crate::platform::platform().runs_programs() {
            self.open_external_item(path, cx);
            return;
        }
        let window = self.reporting_window();
        cx.spawn(async move |this, cx| {
            let target = path.clone();
            let program = tokio::task::spawn_blocking(move || {
                crate::platform::platform().program_at(&target)
            })
            .await
            .ok()
            .flatten();
            let _ = this.update(cx, |this, cx| {
                if let Some(window) = window {
                    this.enter_window(window);
                }
                match program {
                    Some(program) => this.ask_run_program(path, program, Vec::new(), window, cx),
                    None => this.open_external_item(path, cx),
                }
            });
        })
        .detach();
    }

    /// Opens files selected together, running none of them.
    pub(super) fn open_files_together(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let window = self.reporting_window();
        cx.spawn(async move |this, cx| {
            let together = tokio::task::spawn_blocking(move || {
                let programs = crate::platform::platform().programs_at(&paths);
                sorted_together(paths, programs)
            })
            .await
            .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if let Some(window) = window {
                    this.enter_window(window);
                }
                for path in together.open {
                    this.open_external_item(path, cx);
                }
                for (path, program) in together.show {
                    this.show_program(path, program, cx);
                }
                if together.left_out > 0 {
                    this.toast(
                        ToastKind::Info,
                        Message::ProgramsNotRun,
                        String::new(),
                        together.left_out,
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Adds « Run as a program » under Open to the item menu being opened, when the item,
    /// selected alone, may be a program. The row is there at once, so that none moves under
    /// the pointer, and is enabled once the file has been read.
    pub(crate) fn offer_run_as_program(&mut self, clicked: &str, cx: &mut Context<Self>) {
        // A chooser answers another application: nothing runs from it.
        if !crate::platform::platform().runs_programs()
            || self.chooser.is_some()
            || self.context_action_paths(clicked).len() != 1
        {
            return;
        }
        let path = clicked.to_owned();
        let Some(file) = self
            .files_for_action(std::slice::from_ref(&path), false)
            .pop()
            .filter(may_be_program)
        else {
            return;
        };
        let seen: MenuFile = (path.clone(), file.modified, file.mode);
        if self.run_program_refused.contains(&seen) {
            return;
        }
        let open = cx.i18n().text(Message::Open);
        let label = cx.i18n().text(Message::RunAsProgram).to_string();
        let row = run_row(cx.entity(), label.clone(), path.clone(), false);
        let Some(menu) = self.context_menus.first_mut() else {
            return;
        };
        let ContextMenuContent::Items(items) = &mut menu.content else {
            return;
        };
        if !place_row(items, &open, row) {
            return;
        }
        let menu_scroll = menu.scroll_handle.clone();
        cx.spawn(async move |this, cx| {
            let target = path.clone();
            let program = tokio::task::spawn_blocking(move || {
                crate::platform::platform().program_at(&target)
            })
            .await
            .ok()
            .flatten();
            let _ = this.update(cx, |this, cx| {
                if program.is_none() {
                    // Disabled in this menu, absent from the next one.
                    this.run_program_refused.insert(seen);
                    return;
                }
                let row = run_row(cx.entity(), label.clone(), path, true);
                let menu = this
                    .context_menus
                    .first_mut()
                    .filter(|menu| std::rc::Rc::ptr_eq(&menu.scroll_handle.0, &menu_scroll.0));
                if let Some(ContextMenuContent::Items(items)) = menu.map(|menu| &mut menu.content) {
                    replace_row(items, &label, row);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// « Run as a program », from the menu of the item.
    pub(crate) fn run_as_program(&mut self, path: String, cx: &mut Context<Self>) {
        let window = self.reporting_window();
        cx.spawn(async move |this, cx| {
            let target = path.clone();
            let program = tokio::task::spawn_blocking(move || {
                crate::platform::platform().program_at(&target)
            })
            .await
            .ok()
            .flatten();
            let _ = this.update(cx, |this, cx| {
                if let Some(window) = window {
                    this.enter_window(window);
                }
                match program {
                    Some(program) => match runs_directly(&program) {
                        Some(terminal) => {
                            this.run_program_now(path, program, Vec::new(), terminal, cx)
                        }
                        None => this.ask_run_program(path, program, Vec::new(), window, cx),
                    },
                    None => this.run_failed(&RunError::Changed, cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn ask_run_program(
        &mut self,
        path: String,
        program: Program,
        files: Vec<String>,
        window: Option<WindowId>,
        cx: &mut Context<Self>,
    ) {
        if self.run_program.is_some() {
            // One question at a time: the one that waits, maybe behind this window, is shown.
            use super::dialog_windows::{activate_window_of, DialogKind};
            cx.defer(|cx| activate_window_of(DialogKind::RunProgram, cx));
            return;
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.run_program = Some(RunProgramPrompt {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            path,
            program,
            files,
            window,
            cancel: cx.focus_handle(),
            show: cx.focus_handle(),
            terminal: cx.focus_handle(),
            run: cx.focus_handle(),
        });
        cx.notify();
    }

    pub(crate) fn answer_run_program(&mut self, answer: RunAnswer, cx: &mut Context<Self>) {
        let Some(prompt) = self.run_program.take() else {
            return;
        };
        if let Some(window) = prompt.window {
            self.enter_window(window);
        }
        let RunProgramPrompt {
            path,
            program,
            files,
            ..
        } = prompt;
        match answer {
            RunAnswer::Cancel => {}
            RunAnswer::Show => self.show_program(path, program, cx),
            RunAnswer::Run => {
                let terminal = program.terminal == ProgramTerminal::Required;
                self.run_program_now(path, program, files, terminal, cx);
            }
            RunAnswer::Terminal => self.run_program_now(path, program, files, true, cx),
        }
        cx.notify();
    }

    fn run_program_now(
        &mut self,
        path: String,
        program: Program,
        files: Vec<String>,
        terminal: bool,
        cx: &mut Context<Self>,
    ) {
        self.pause_viewer_media_for_external_open(&path, cx);
        let closing = cx.i18n().text(Message::RunProgramPressEnter).to_string();
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                crate::platform::platform().run_program(&path, &program, &files, terminal, &closing)
            })
            .await
            .unwrap_or_else(|error| Err(RunError::Other(error.to_string())));
            if let Err(error) = result {
                let _ = this.update(cx, |this, cx| this.run_failed(&error, cx));
            }
        })
        .detach();
    }

    fn show_program(&mut self, path: String, program: Program, cx: &mut Context<Self>) {
        self.pause_viewer_media_for_external_open(&path, cx);
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                crate::platform::platform().show_program(&path, &program)
            })
            .await
            .unwrap_or_else(|error| Err(RunError::Other(error.to_string())));
            if let Err(error) = result {
                let _ = this.update(cx, |this, cx| this.run_failed(&error, cx));
            }
        })
        .detach();
    }

    pub(super) fn run_failed(&mut self, error: &RunError, cx: &mut Context<Self>) {
        let detail = run_error_text(error, cx.i18n());
        self.toast(ToastKind::Error, Message::RunProgramFailed, detail, 0, cx);
        cx.notify();
    }
}

/// The « Run as a program » row of the item at `path`, disabled until it proves one.
fn run_row(handle: Entity<OxydeApp>, label: String, path: String, enabled: bool) -> DropdownItem {
    let mut item = DropdownItem::new(label, move |_, app| {
        if !enabled {
            return;
        }
        handle.update(app, |this, cx| {
            this.context_menus.clear();
            this.run_as_program(path.clone(), cx);
            cx.notify();
        });
    })
    .icon(IconName::Play);
    item.is_dimmed = !enabled;
    item
}

/// Puts `row` under the row labelled `open`; false in a menu without one.
fn place_row(items: &mut Vec<DropdownItem>, open: &str, row: DropdownItem) -> bool {
    let Some(at) = items.iter().position(|item| item.label == open) else {
        return false;
    };
    items.insert(at + 1, row);
    true
}

/// Replaces the row labelled `label` where it is.
fn replace_row(items: &mut [DropdownItem], label: &str, row: DropdownItem) {
    if let Some(item) = items.iter_mut().find(|item| item.label == label) {
        *item = row;
    }
}

#[cfg(test)]
#[path = "tests/run_program.rs"]
mod tests;
