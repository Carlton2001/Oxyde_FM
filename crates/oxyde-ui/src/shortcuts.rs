//! Every keyboard shortcut of the main window, once. The file views' key handler
//! reads its command here, and menus, tooltips and the shortcuts page show the keys
//! from here, in the interface's language, so a label never names a dead key.

use crate::i18n::{I18n, Message};
use gpui::Keystroke;

/// One way to type a command: a key, as GPUI names it, and its modifiers. `shift`
/// is `None` where either works, as for keys AZERTY types with Shift (`.`, `+`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chord {
    pub key: &'static str,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: Option<bool>,
}

const fn key(key: &'static str) -> Chord {
    Chord {
        key,
        ctrl: false,
        alt: false,
        shift: Some(false),
    }
}

impl Chord {
    const fn ctrl(mut self) -> Self {
        self.ctrl = true;
        self
    }
    const fn alt(mut self) -> Self {
        self.alt = true;
        self
    }
    const fn shift(mut self) -> Self {
        self.shift = Some(true);
        self
    }
    const fn any_shift(mut self) -> Self {
        self.shift = None;
        self
    }

    /// Whether `keystroke` types this chord. Super and Fn never take part.
    pub(crate) fn matches(&self, keystroke: &Keystroke) -> bool {
        let m = keystroke.modifiers;
        keystroke.key == self.key
            && m.control == self.ctrl
            && m.alt == self.alt
            && self.shift.is_none_or(|shift| shift == m.shift)
            && !m.platform
            && !m.function
    }

    /// The chord as the platform writes it, in the interface's language:
    /// « Ctrl+Maj+N » in French, « Strg+Umschalt+N » in German.
    pub(crate) fn label(&self, i18n: &I18n) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push(i18n.text(Message::KeyCtrl).to_string());
        }
        if self.alt {
            parts.push(i18n.text(Message::KeyAlt).to_string());
        }
        if self.shift == Some(true) {
            parts.push(i18n.text(Message::KeyShift).to_string());
        }
        parts.push(key_label(self.key, i18n));
        parts.join("+")
    }
}

/// A key's name on keyboards of the interface's language.
pub(crate) fn key_label(key: &str, i18n: &I18n) -> String {
    let message = match key {
        "enter" => Message::KeyEnter,
        "delete" => Message::KeyDelete,
        "backspace" => Message::KeyBackspace,
        "tab" => Message::KeyTab,
        "escape" => Message::KeyEscape,
        "space" => Message::KeySpace,
        "pageup" => Message::KeyPageUp,
        "pagedown" => Message::KeyPageDown,
        "home" => Message::KeyHome,
        "end" => Message::KeyEnd,
        "menu" => Message::KeyMenu,
        "left" => return "←".into(),
        "right" => return "→".into(),
        "up" => return "↑".into(),
        "down" => return "↓".into(),
        "add" => return "+".into(),
        "subtract" => return "-".into(),
        other => return other.to_uppercase(),
    };
    i18n.text(message).to_string()
}

/// What a shortcut of the main window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Command {
    Open,
    OpenInNewTab,
    OpenInNewWindow,
    Properties,
    Rename,
    Delete,
    DeletePermanently,
    Cut,
    Copy,
    CopyPath,
    CopyName,
    Paste,
    /// Create link, or Create shortcut, of what is selected.
    CreateLink,
    PasteLink,
    Undo,
    Redo,
    SelectAll,
    SelectNone,
    InvertSelection,
    NewFolder,
    SplitPanel,
    ReopenClosedTab,
    NextTab,
    PreviousTab,
    /// Tab and F6: the sidebar, each pane's path and files, then the settings.
    NextRegion,
    PreviousRegion,
    Refresh,
    Back,
    Forward,
    Up,
    /// Backspace: back while there is history, else up.
    BackOrUp,
    Location,
    QuickSearch,
    ToggleHidden,
    Terminal,
    CalculateSizes,
    Viewer,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ContextMenu,
    /// Ctrl+Space: selects the cursor's entry or takes it out of the selection.
    ToggleCursor,
    /// Escape on a quick search's results: back to the folder searched.
    EndSearch,
    NewTab,
    CloseTab,
    /// Alt and a digit: the tab at that place.
    GoToTab,
    MoveTabLeft,
    MoveTabRight,
    NewWindow,
    Settings,
    ViewDetails,
    ViewTiles,
    ViewGrid,
    GridLarger,
    GridSmaller,
    /// F1: the list of shortcuts, in the settings.
    Help,
}

impl Command {
    /// Every command, in the order the file views look for them.
    pub(crate) const ALL: [Self; 56] = [
        Self::Open,
        Self::OpenInNewTab,
        Self::OpenInNewWindow,
        Self::Properties,
        Self::Rename,
        Self::Delete,
        Self::DeletePermanently,
        Self::Cut,
        Self::Copy,
        Self::CopyPath,
        Self::CopyName,
        Self::Paste,
        Self::CreateLink,
        Self::PasteLink,
        Self::Undo,
        Self::Redo,
        Self::SelectAll,
        Self::SelectNone,
        Self::InvertSelection,
        Self::NewFolder,
        Self::SplitPanel,
        Self::ReopenClosedTab,
        Self::NextTab,
        Self::PreviousTab,
        Self::NextRegion,
        Self::PreviousRegion,
        Self::Refresh,
        Self::Back,
        Self::Forward,
        Self::Up,
        Self::BackOrUp,
        Self::Location,
        Self::QuickSearch,
        Self::ToggleHidden,
        Self::Terminal,
        Self::CalculateSizes,
        Self::Viewer,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomReset,
        Self::ContextMenu,
        Self::ToggleCursor,
        Self::EndSearch,
        Self::NewTab,
        Self::CloseTab,
        Self::GoToTab,
        Self::MoveTabLeft,
        Self::MoveTabRight,
        Self::NewWindow,
        Self::Settings,
        Self::ViewDetails,
        Self::ViewTiles,
        Self::ViewGrid,
        Self::GridLarger,
        Self::GridSmaller,
        Self::Help,
    ];

    /// The ways to type it, the one labels show first.
    pub(crate) fn chords(self) -> &'static [Chord] {
        match self {
            Self::Open => const { &[key("enter")] },
            Self::OpenInNewTab => const { &[key("enter").ctrl()] },
            Self::OpenInNewWindow => const { &[key("enter").shift()] },
            // Nautilus writes Ctrl+I, Explorer Alt+Enter: both work everywhere.
            Self::Properties if cfg!(target_os = "windows") => {
                const { &[key("enter").alt(), key("i").ctrl()] }
            }
            Self::Properties => const { &[key("i").ctrl(), key("enter").alt()] },
            Self::Rename => const { &[key("f2")] },
            Self::Delete => const { &[key("delete")] },
            Self::DeletePermanently => const { &[key("delete").shift()] },
            Self::Cut => const { &[key("x").ctrl()] },
            Self::Copy => const { &[key("c").ctrl()] },
            Self::CopyPath => const { &[key("c").ctrl().shift()] },
            Self::CopyName => const { &[key("c").ctrl().alt()] },
            Self::Paste => const { &[key("v").ctrl()] },
            // Nautilus's keys, which Explorer leaves free.
            Self::CreateLink => const { &[key("m").ctrl().shift()] },
            Self::PasteLink => const { &[key("m").ctrl()] },
            Self::Undo => const { &[key("z").ctrl()] },
            // Windows writes Ctrl+Y, GNOME Ctrl+Shift+Z: both work everywhere.
            Self::Redo if cfg!(target_os = "windows") => {
                const { &[key("y").ctrl(), key("z").ctrl().shift()] }
            }
            Self::Redo => const { &[key("z").ctrl().shift(), key("y").ctrl()] },
            Self::SelectAll => const { &[key("a").ctrl()] },
            Self::SelectNone => const { &[key("a").ctrl().shift()] },
            Self::InvertSelection => const { &[key("i").ctrl().shift()] },
            Self::NewFolder => const { &[key("n").ctrl().shift()] },
            // Dolphin's split key, Ctrl+N opening a window as everywhere.
            Self::SplitPanel => const { &[key("f3")] },
            Self::ReopenClosedTab => const { &[key("t").ctrl().shift()] },
            Self::NextTab => const { &[key("tab").ctrl(), key("pagedown").ctrl()] },
            Self::PreviousTab => const { &[key("tab").ctrl().shift(), key("pageup").ctrl()] },
            Self::NextRegion => const { &[key("f6"), key("tab")] },
            Self::PreviousRegion => const { &[key("f6").shift(), key("tab").shift()] },
            Self::Refresh => const { &[key("f5"), key("r").ctrl()] },
            Self::Back => const { &[key("left").alt()] },
            Self::Forward => const { &[key("right").alt()] },
            Self::Up => const { &[key("up").alt()] },
            Self::BackOrUp => const { &[key("backspace")] },
            // Explorer's own keys for its address bar.
            Self::Location if cfg!(target_os = "windows") => {
                const { &[key("l").ctrl(), key("d").alt(), key("f4")] }
            }
            Self::Location => const { &[key("l").ctrl()] },
            Self::QuickSearch if cfg!(target_os = "windows") => {
                const { &[key("f").ctrl(), key("e").ctrl()] }
            }
            Self::QuickSearch => const { &[key("f").ctrl()] },
            Self::ToggleHidden => const { &[key("h").ctrl()] },
            // AZERTY types the full stop with Shift.
            Self::Terminal => const { &[key(".").ctrl().any_shift()] },
            Self::CalculateSizes => const { &[key("s").alt().shift()] },
            Self::Viewer => const { &[key("v").alt()] },
            Self::ZoomIn => {
                const {
                    &[
                        key("+").ctrl().any_shift(),
                        key("=").ctrl().any_shift(),
                        key("add").ctrl().any_shift(),
                    ]
                }
            }
            Self::ZoomOut => const { &[key("-").ctrl(), key("subtract").ctrl()] },
            Self::ZoomReset => const { &[key("0").ctrl()] },
            Self::ContextMenu => const { &[key("menu").any_shift(), key("f10").shift()] },
            Self::ToggleCursor => const { &[key("space").ctrl()] },
            Self::EndSearch => const { &[key("escape")] },
            Self::NewTab => const { &[key("t").ctrl()] },
            Self::CloseTab => const { &[key("w").ctrl()] },
            Self::GoToTab => {
                const {
                    &[
                        key("1").alt(),
                        key("2").alt(),
                        key("3").alt(),
                        key("4").alt(),
                        key("5").alt(),
                        key("6").alt(),
                        key("7").alt(),
                        key("8").alt(),
                        key("9").alt(),
                    ]
                }
            }
            Self::MoveTabLeft => const { &[key("pageup").ctrl().shift()] },
            Self::MoveTabRight => const { &[key("pagedown").ctrl().shift()] },
            Self::NewWindow => const { &[key("n").ctrl()] },
            Self::Settings => const { &[key(",").ctrl()] },
            Self::ViewDetails => const { &[key("1").ctrl()] },
            Self::ViewTiles => const { &[key("2").ctrl()] },
            Self::ViewGrid => const { &[key("3").ctrl()] },
            // Ctrl with + and - zooms the interface: Alt sizes the grid's cards.
            Self::GridLarger => {
                const {
                    &[
                        key("+").alt().any_shift(),
                        key("=").alt().any_shift(),
                        key("add").alt().any_shift(),
                    ]
                }
            }
            Self::GridSmaller => const { &[key("-").alt(), key("subtract").alt()] },
            Self::Help => const { &[key("f1")] },
        }
    }

    /// A command of the window rather than of the files, which works from the sidebar
    /// and the settings too.
    pub(crate) fn of_window(self) -> bool {
        matches!(
            self,
            Self::SplitPanel
                | Self::ReopenClosedTab
                | Self::NextTab
                | Self::PreviousTab
                | Self::Refresh
                | Self::Back
                | Self::Forward
                | Self::Up
                | Self::Location
                | Self::QuickSearch
                | Self::ToggleHidden
                | Self::Viewer
                | Self::ZoomIn
                | Self::ZoomOut
                | Self::ZoomReset
                | Self::NewTab
                | Self::CloseTab
                | Self::GoToTab
                | Self::MoveTabLeft
                | Self::MoveTabRight
                | Self::NewWindow
                | Self::Settings
                | Self::ViewDetails
                | Self::ViewTiles
                | Self::ViewGrid
                | Self::GridLarger
                | Self::GridSmaller
                | Self::Help
        )
    }

    /// The command `keystroke` types, if any.
    pub(crate) fn find(keystroke: &Keystroke) -> Option<Self> {
        Self::ALL.into_iter().find(|command| {
            command
                .chords()
                .iter()
                .any(|chord| chord.matches(keystroke))
        })
    }

    /// Its first chord, as menus and tooltips show it.
    pub(crate) fn label(self, i18n: &I18n) -> String {
        self.chords()[0].label(i18n)
    }

    /// Every chord, « F5 / Ctrl+R », as the toolbar's tooltips show it.
    pub(crate) fn labels(self, i18n: &I18n) -> String {
        self.chords()
            .iter()
            .map(|chord| chord.label(i18n))
            .collect::<Vec<_>>()
            .join(" / ")
    }

    /// The command a menu entry stands for, by its label: menus of the file list,
    /// of text fields and of the undo history show its keys.
    pub(crate) fn of_menu_label(label: &str, i18n: &I18n) -> Option<Self> {
        [
            (Message::Open, Self::Open),
            (Message::OpenNewTab, Self::OpenInNewTab),
            (Message::OpenTerminal, Self::Terminal),
            (Message::Cut, Self::Cut),
            (Message::Copy, Self::Copy),
            (Message::CopyName, Self::CopyName),
            (Message::CopyPath, Self::CopyPath),
            (Message::Paste, Self::Paste),
            (Message::CreateLink, Self::CreateLink),
            (Message::CreateShortcut, Self::CreateLink),
            (Message::PasteLink, Self::PasteLink),
            (Message::PasteShortcut, Self::PasteLink),
            (Message::Rename, Self::Rename),
            (Message::BatchRename, Self::Rename),
            (Message::Delete, Self::Delete),
            (Message::Properties, Self::Properties),
            (Message::NewFolder, Self::NewFolder),
            (Message::SelectAll, Self::SelectAll),
            (Message::InvertSelection, Self::InvertSelection),
        ]
        .into_iter()
        .find_map(|(message, command)| (label == i18n.text(message).as_ref()).then_some(command))
    }
}

#[cfg(test)]
#[path = "shortcuts/tests/registry.rs"]
mod registry_tests;
