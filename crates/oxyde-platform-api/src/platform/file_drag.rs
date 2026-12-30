//! Plain data exchanged with the native UI-thread drag session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileDropEffect {
    #[default]
    None,
    Copy,
    Move,
    /// The target links to the items: a shortcut, or a program pinned to the taskbar.
    Link,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDropPhase {
    Enter,
    Over,
    Leave,
    Drop,
}

pub struct NativeFileDrop {
    pub phase: FileDropPhase,
    /// Captured once at Enter; later events refer to that same selection.
    pub paths: Vec<String>,
    /// Physical client coordinates, including on mixed-DPI desktops.
    pub position: [i32; 2],
    pub control: bool,
    pub shift: bool,
    /// Dragged with the secondary button, as seen while the pointer moved: at Drop, the
    /// button is already released.
    pub secondary: bool,
    pub can_copy: bool,
    pub can_move: bool,
    pub can_link: bool,
    /// At Drop only, for files the source provides as streams instead of paths:
    /// `paths` then name them in a staging folder that does not exist yet.
    pub streamed: Option<StreamedFiles>,
    /// The source provides streams: before the drop, `paths` name no file.
    pub virtual_files: bool,
}

/// Files another application holds only as streams (an Explorer ZIP folder,
/// Outlook attachments and messages). Dropping it unused aborts the transfer.
pub struct StreamedFiles(pub Box<dyn StreamedSource>);

pub trait StreamedSource: Send {
    /// Blocking: writes every file into the staging folder.
    fn extract(self: Box<Self>) -> Result<(Vec<String>, DropStaging), String>;
}

impl StreamedFiles {
    /// Blocking: the top-level items written, and the guard removing them.
    pub fn extract(self) -> Result<(Vec<String>, DropStaging), String> {
        self.0.extract()
    }
}

/// A staging folder removed in the background when the guard is dropped.
pub struct DropStaging(std::path::PathBuf);
impl DropStaging {
    /// Only a directory created by this call may be cleaned up on drop.
    pub fn create(path: std::path::PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for DropStaging {
    fn drop(&mut self) {
        let path = std::mem::take(&mut self.0);
        if path.as_os_str().is_empty() {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("drop-staging".into())
            .spawn(move || {
                if let Err(error) = std::fs::remove_dir_all(&path) {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        log::warn!("Cannot remove drop staging {}: {error}", path.display());
                    }
                }
            });
    }
}

/// What a native session offers besides the paths, read in the background beforehand.
#[derive(Clone, Default)]
pub struct FileDragItems(pub Option<Vec<u8>>);

pub struct FileDragFeedback {
    pub effect: FileDropEffect,
    /// Release/cancellation ends the preview before a potentially slow native Drop.
    pub dismiss_preview: bool,
    pub finished: bool,
    pub cancelled: bool,
    /// Only an explicitly confirmed unoptimized native move needs source cleanup.
    pub delete_sources: bool,
    /// The target under the pointer draws its own action or refusal beside it (the taskbar).
    pub target_draws_action: bool,
}
