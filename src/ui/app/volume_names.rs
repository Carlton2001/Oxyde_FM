//! Names the user gives volumes in Oxyde, kept by filesystem UUID. The disks keep their
//! own labels, which Windows and the other applications go on showing.
use super::OxydeApp;
use crate::ui::i18n::I18nContext;
use gpui::*;

/// The volume the rename dialog names in place of a file.
#[derive(Clone)]
pub(crate) struct VolumeRename {
    pub(crate) id: String,
    /// What the system calls it, which an empty name gives back: the field's placeholder.
    pub(crate) system_name: String,
    pub(crate) icon: &'static str,
}

impl OxydeApp {
    /// Whether the drive at `path` can be given a name of the user's.
    pub(crate) fn volume_can_be_named(&self, path: &str) -> bool {
        self.places
            .drives
            .iter()
            .any(|drive| drive.path == path && drive.volume_id.is_some())
    }

    /// Opens the rename dialog on the drive at `path`, its current name selected.
    pub(crate) fn begin_volume_rename(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drive) = self.places.drives.iter().find(|drive| drive.path == path) else {
            return;
        };
        let Some(id) = drive.volume_id.clone() else {
            return;
        };
        let system_name = crate::ui::format::system_drive_name(drive, cx.i18n());
        let current = crate::ui::format::drive_name(drive, cx);
        let volume = VolumeRename {
            id,
            system_name: system_name.clone(),
            icon: crate::ui::components::icons::drive_icon_path(drive),
        };
        let selection = 0..current.len();
        self.open_name_field(
            path,
            true,
            current,
            selection,
            false,
            system_name.into(),
            window,
            cx,
        );
        if self.editing_path.is_some() {
            self.volume_rename = Some(volume);
        }
    }

    /// Keeps the dialog's name for the volume; an empty one, or the system's own, gives
    /// the volume back the name the system gives it.
    pub(super) fn submit_volume_rename(&mut self, volume: VolumeRename, cx: &mut Context<Self>) {
        let name = self.editing_text.trim().to_string();
        self.cancel_rename(cx);
        let mut names = self.config.volume_names.clone();
        if name.is_empty() || name == volume.system_name {
            names.remove(&volume.id);
        } else {
            names.insert(volume.id, name);
        }
        if names == self.config.volume_names {
            return;
        }
        self.config.volume_names = names.clone();
        cx.set_global(crate::ui::format::VolumeNames(names));
        self.save_preferences(cx);
        // Sidebars, tabs and Properties of every window name the volume afresh.
        cx.refresh_windows();
    }
}
