//! Files dropped on a program, as in Explorer: the Shell hands them to the file's own
//! drop handler, which quotes their paths, sets the working folder, asks for elevation
//! and reports a command line too long. A shortcut to a folder or to an archive receives
//! them as its target would, by Oxyde's own operations.
//!
//! Many other files have a drop handler: a library moves what it is given, « Send to »
//! targets mail or compress it. Only what runs is handed a drop, and only to copy or link.
use super::windows_com::ComApartment;
use super::windows_open_with::on_own_thread;
use super::windows_shell_selection::shell_selection;
use crate::platform::{DropOnFile, RunError};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    IDropTarget, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::UI::Shell::{BHID_DataObject, BHID_SFUIObject, IShellItem};

/// Programs, and the scripts of Windows Script Host.
const RUNS: [&str; 12] = [
    "exe", "com", "bat", "cmd", "scr", "pif", "js", "jse", "vbs", "vbe", "wsf", "wsh",
];

/// What a file does with a drop.
enum Taker {
    /// Its drop handler. `batch`: what `cmd` then reads before the dropped files.
    Shell {
        batch: Option<Batch>,
    },
    Folder(PathBuf),
}

struct Batch {
    /// The program, with the shortcut's arguments.
    line: String,
    /// `cmd` itself: it takes the first and the last quote off what follows `/c`, and a
    /// quoted name may no longer be.
    unquotes: bool,
}

/// What dropping files on the file at `path` does; None when it starts nothing.
pub(super) fn probe(path: &str) -> Option<DropOnFile> {
    let file = crate::utils::path_text::decode(path);
    // By its name first: nothing else starts a thread or asks the Shell.
    if !has_extension(&file, &RUNS) && !is_shortcut(&file) {
        return None;
    }
    on_own_thread(|| Ok(look(path, &file))).ok().flatten()
}

fn look(path: &str, file: &Path) -> Option<DropOnFile> {
    let _com = ComApartment::sta().ok()?;
    if let Taker::Folder(folder) = taker(file)? {
        return Some(DropOnFile::Folder(crate::utils::path_text::encode(&folder)));
    }
    // Any file tells whether the handler takes files: the item itself is at hand.
    let (handler, data) = bound(path, std::slice::from_ref(&path.to_owned())).ok()?;
    let effect = enter(&handler, &data).ok()?;
    // SAFETY: the handler entered just above, in this apartment.
    let _ = unsafe { handler.DragLeave() };
    (effect != DROPEFFECT_NONE).then_some(DropOnFile::Shell)
}

/// What the file at `path` does with a drop, told by its name and, for a shortcut, by
/// what it opens. The caller holds a COM apartment.
fn taker(path: &Path) -> Option<Taker> {
    if !is_shortcut(path) {
        return runs(path, "");
    }
    let link = super::windows_shortcuts::link(path)?;
    let Some(target) = link.target else {
        // Without a file, only an application the Shell starts itself.
        return link.application.then_some(Taker::Shell { batch: None });
    };
    // The Shell would accept the drop, to say afterwards that the target is gone.
    if !target.exists() {
        return None;
    }
    if target.is_dir() || crate::utils::archive::is_writable_archive(&target) {
        return Some(Taker::Folder(target));
    }
    runs(&target, &link.arguments)
}

/// The program `file` started by a drop, after `arguments` of its own.
fn runs(file: &Path, arguments: &str) -> Option<Taker> {
    if !has_extension(file, &RUNS) {
        return None;
    }
    let named = |name: &str| {
        file.file_name()
            .is_some_and(|own| own.eq_ignore_ascii_case(name))
    };
    // PowerShell reads an appended path as code, unless it follows a script.
    if (named("powershell.exe") || named("pwsh.exe")) && !runs_a_script(arguments) {
        return None;
    }
    let unquotes = named("cmd.exe");
    let batch = (unquotes || has_extension(file, &["bat", "cmd"])).then(|| Batch {
        line: format!("{} {arguments}", file.display()),
        unquotes,
    });
    Some(Taker::Shell { batch })
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|extension| {
        extensions
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

fn is_shortcut(path: &Path) -> bool {
    has_extension(path, &["lnk"])
}

/// Whether PowerShell, given `arguments`, takes what follows them as the arguments of a
/// script: `-File` comes before any command.
fn runs_a_script(arguments: &str) -> bool {
    /// Parameters whose value is the next word.
    const VALUED: [&str; 8] = [
        "executionpolicy",
        "windowstyle",
        "version",
        "inputformat",
        "outputformat",
        "workingdirectory",
        "configurationname",
        "settingsfile",
    ];
    let mut words = words(arguments).into_iter();
    while let Some(word) = words.next() {
        // PowerShell takes typographic dashes too.
        let Some(name) = word.strip_prefix(['-', '/', '\u{2013}', '\u{2014}', '\u{2015}']) else {
            return false;
        };
        let name = name.to_ascii_lowercase();
        if name.is_empty() {
            return false;
        }
        if "file".starts_with(&name) {
            return true;
        }
        if ["command", "encodedcommand"]
            .iter()
            .any(|command| command.starts_with(&name))
            || ["ec", "cwa", "commandwithargs"].contains(&name.as_str())
        {
            return false;
        }
        if VALUED.iter().any(|valued| valued.starts_with(&name))
            || ["ep", "wd", "of", "if"].contains(&name.as_str())
        {
            words.next();
        }
    }
    false
}

/// The words of a command line, quotes removed.
fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let (mut word, mut quoted, mut started) = (String::new(), false, false);
    for c in line.chars() {
        if c == '"' {
            quoted = !quoted;
            started = true;
        } else if c.is_whitespace() && !quoted {
            if std::mem::take(&mut started) {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word.push(c);
            started = true;
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// The name among the dropped `files` that `cmd`, running `batch`, would read as more
/// than a name. The Shell quotes a path that has a space and no other: `&` and `^` then
/// split the line, and two `%` anywhere in it make a variable.
fn read_by_cmd(files: &[String], batch: &Batch) -> Option<String> {
    let files: Vec<String> = files
        .iter()
        .map(|file| {
            crate::utils::path_text::decode(file)
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let part = |path: &str, marks: &[char]| {
        path.split(['\\', '/'])
            .find(|part| part.contains(marks))
            .map(str::to_owned)
    };
    let unquoted = files
        .iter()
        .filter(|file| batch.unquotes || !file.contains(' '));
    if let Some(name) = unquoted
        .into_iter()
        .find_map(|file| part(file, &['&', '^']))
    {
        return Some(name);
    }
    let percents = |text: &str| text.matches('%').count();
    let dropped: usize = files.iter().map(|file| percents(file)).sum();
    (dropped + percents(&batch.line) >= 2)
        .then(|| files.iter().find_map(|file| part(file, &['%'])))
        .flatten()
}

/// The drop handler of the file at `path`, and `files` as the Shell drags them.
fn bound(path: &str, files: &[String]) -> Result<(IDropTarget, IDataObject), String> {
    let text = |error: crate::models::CommandError| error.to_string();
    let item = shell_selection(std::slice::from_ref(&path.to_owned())).map_err(text)?;
    let files = shell_selection(files).map_err(text)?;
    // SAFETY: COM calls on the arrays just made, in the caller's apartment.
    unsafe {
        let item: IShellItem = item.GetItemAt(0).map_err(|error| error.to_string())?;
        let handler = item
            .BindToHandler(None, &BHID_SFUIObject)
            .map_err(|error| error.to_string())?;
        let data = files
            .BindToHandler(None, &BHID_DataObject)
            .map_err(|error| error.to_string())?;
        Ok((handler, data))
    }
}

/// Where a drag with the primary button starts over `handler`: what it would do.
fn enter(handler: &IDropTarget, data: &IDataObject) -> Result<DROPEFFECT, String> {
    let mut effect = offered();
    // SAFETY: the data object outlives the call.
    unsafe { handler.DragEnter(data, MK_LBUTTON, POINTL::default(), &mut effect) }
        .map_err(|error| error.to_string())?;
    Ok(effect)
}

/// Never a move: the program gets paths, its files stay.
fn offered() -> DROPEFFECT {
    DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0)
}

/// Hands `files` to the program at `path`. Returns once the Shell is done, the dialogs
/// it shows closed.
pub(super) fn drop_files(path: &str, files: &[String]) -> Result<(), RunError> {
    on_own_thread(|| Ok(hand(path, files))).unwrap_or_else(|error| Err(RunError::Other(error)))
}

fn hand(path: &str, files: &[String]) -> Result<(), RunError> {
    let _com = ComApartment::sta().map_err(|error| RunError::Other(error.to_string()))?;
    // Read again: the file may have changed since the drag passed over it.
    let Some(Taker::Shell { batch }) = taker(&crate::utils::path_text::decode(path)) else {
        return Err(RunError::Changed);
    };
    if let Some(name) = batch.and_then(|batch| read_by_cmd(files, &batch)) {
        return Err(RunError::UnsafeName(name));
    }
    let (handler, data) = bound(path, files).map_err(RunError::Other)?;
    if enter(&handler, &data).map_err(RunError::Other)? == DROPEFFECT_NONE {
        // SAFETY: the handler entered just above, in this apartment.
        let _ = unsafe { handler.DragLeave() };
        return Err(RunError::NotAllowed);
    }
    let mut effect = offered();
    // SAFETY: as for DragEnter; the drop ends the drag it started.
    unsafe { handler.Drop(&data, MK_LBUTTON, POINTL::default(), &mut effect) }
        .map_err(|error| RunError::Other(error.to_string()))
}

#[cfg(test)]
#[path = "windows_drop_on_file/tests/probe.rs"]
mod tests;
