//! Items the system runs as programs. Linux opens every file with `xdg-open`, which runs
//! none of them: Oxyde asks before running one. Windows runs its programs by opening them.
use std::ffi::OsString;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramKind {
    /// An ELF executable.
    Binary,
    AppImage,
    /// A file starting with `#!`.
    Script,
    /// A `.desktop` file of `Type=Application`.
    DesktopEntry,
}

/// Whether the program is run in a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramTerminal {
    Never,
    /// On request, to see what it writes.
    Offered,
    /// Always, as a desktop entry with `Terminal=true` asks.
    Required,
}

/// Why a program cannot be run as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunBlock {
    /// Its volume is mounted `noexec`.
    NoExecVolume,
    /// It lacks the permission to run, which its read-only volume cannot give it.
    ReadOnlyVolume,
    /// The user may not run it.
    Permission,
}

/// The file that was asked about, so that another one swapped in is not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramStamp {
    pub device: u64,
    pub inode: u64,
    pub size: u64,
    pub modified: (i64, i64),
    /// When the inode last changed, which a rewrite cannot set back as it can the date.
    pub changed: (i64, i64),
}

/// What a desktop entry starts, read once: what is shown is what runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// Its name in the user's language, which can lie.
    pub name: String,
    /// The program and its arguments, field codes replaced.
    pub arguments: Vec<OsString>,
    /// The working folder it asks for.
    pub folder: Option<String>,
    /// The entry does not start without it.
    pub try_exec: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub kind: ProgramKind,
    pub terminal: ProgramTerminal,
    /// What a desktop entry starts.
    pub launch: Option<Launch>,
    /// Running it first gives its owner the permission to.
    pub needs_permission: bool,
    pub blocked: Option<RunBlock>,
    pub stamp: ProgramStamp,
}

impl Program {
    /// A text file, which can be shown instead of run.
    pub fn is_text(&self) -> bool {
        matches!(self.kind, ProgramKind::Script | ProgramKind::DesktopEntry)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// The file is not the one asked about anymore.
    Changed,
    NotAllowed,
    /// The volume kept the file without the permission it was given.
    PermissionNotKept,
    /// The interpreter of a script, or the loader of a binary, is not installed.
    MissingInterpreter(String),
    /// The lines of a script end as on Windows, which its interpreter's name then keeps.
    WindowsLineEndings,
    /// Built for another kind of computer, or not a program after all.
    WrongFormat,
    MissingFuse,
    NoTerminal,
    /// The program a desktop entry names is not found.
    MissingProgram(String),
    /// No application can show it.
    NoViewer,
    Other(String),
}

/// `text` with what would hide or reorder a part of it replaced: what is shown of a
/// program, its name and its command, reads as it is.
pub fn undisguised(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            // Direction marks, zero width characters and line breaks outside ASCII.
            '\u{61c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}' => '\u{fffd}',
            c if c.is_control() => '\u{fffd}',
            c => c,
        })
        .collect()
}
