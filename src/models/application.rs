//! Applications the desktop offers to open files with.
use std::path::PathBuf;

/// How well an application fits the files, as GNOME's application chooser sorts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ApplicationFit {
    /// Declared for the file type, or used for it before.
    Recommended,
    /// Declared for a parent type, such as plain text for source code.
    Related,
    /// Any other installed application.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationIcon {
    /// An image file of the theme (Linux).
    File(PathBuf),
    /// Pixels read from the application (Windows).
    Pixels(super::MenuIcon),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationChoice {
    /// What names the application to the system again: the desktop entry identifier,
    /// such as `org.gnome.TextEditor.desktop`, or the handler's name on Windows.
    pub id: String,
    pub name: String,
    /// Missing when none is found.
    pub icon: Option<ApplicationIcon>,
    /// Opens these files when they are opened normally.
    pub is_default: bool,
    pub fit: ApplicationFit,
}
