//! Dialogs locked over the main window: rename, compression, network drives, remote
//! credentials, « Open With », formatting, confirmations, the question before continuing as
//! administrator and operation notices. The question
//! about a failed item is one of them, but leaves the main window usable.
use super::DialogKind;
use crate::app::administered::RenameConsent;
use crate::app::OxydeApp;
use gpui::prelude::*;
use gpui::*;

mod notice;
pub(super) use notice::notice_text;
use notice::render_notice;

impl DialogKind {
    pub(super) fn is_fixed(self) -> bool {
        !matches!(self, Self::Trash | Self::Conflict)
    }

    /// Whether the main window takes no input while the prompt is open. A failed item may
    /// wait until the user has freed it there.
    pub(super) fn locks_owner(self) -> bool {
        self.is_fixed() && self != Self::FailedItem
    }

    /// Initial content width, in rems; the height follows the content.
    pub(super) fn fixed_width(self) -> f32 {
        match self {
            // Forms; confirmations and notices keep the narrower width.
            Self::Rename
            | Self::Network
            | Self::RemoteLogin
            | Self::ArchivePassword
            | Self::VolumePassword
            | Self::OpenWith => 30.0,
            Self::Format => 32.0,
            // Four buttons on one line, in German too.
            Self::FailedItem => 35.0,
            Self::RunProgram => 41.0,
            _ => 27.5,
        }
    }

    pub(super) fn fixed_active(self, app: &OxydeApp) -> bool {
        match self {
            Self::Rename => {
                app.editing_path.is_some()
                    && !app.inline_rename
                    && app.rename_consent != RenameConsent::Asked
            }
            Self::Administrator => !app.administrator_prompts.is_empty(),
            // The force prompt replaces the drive dialog while it is shown.
            Self::Network => {
                app.network_dialog.is_some() && app.network_force_confirmation.is_none()
            }
            Self::NetworkForce => app.network_force_confirmation.is_some(),
            Self::RemoteLogin => app.remote_login.is_some(),
            Self::ArchivePassword => app.archive_password.is_some(),
            Self::VolumePassword => app.volume_password.is_some(),
            Self::OpenWith => app.open_with.is_some(),
            Self::TrashDelete => app.pending_trash_delete.is_some(),
            Self::SettingsConfirmation => app.settings_confirmation.is_some(),
            Self::Notice => app.file_operation_notice.is_some(),
            Self::QuitConfirmation => app.quit_confirmation.is_some(),
            Self::OpenMany => app.open_many.is_some(),
            Self::Format => app.format_prompt.is_some(),
            Self::RunProgram => app.run_program.is_some(),
            Self::Trash | Self::Conflict | Self::FailedItem => false,
        }
    }

    /// The window the prompt must open over when it is not the active one: a file
    /// chooser's, for the credentials its network share asks, or the one a name is typed in.
    pub(super) fn fixed_owner(self, app: &OxydeApp) -> Option<AnyWindowHandle> {
        match self {
            Self::RemoteLogin => app.remote_login.as_ref().and_then(|login| login.over),
            // The name typed in the window drawn.
            Self::Rename => app.current_main_window(),
            _ => None,
        }
    }

    pub(super) fn initial_focus(self, app: &OxydeApp, cx: &App) -> Option<FocusHandle> {
        match self {
            Self::Rename => app
                .editing_view
                .as_ref()
                .map(|input| input.read(cx).focus_handle.clone()),
            Self::Network => app
                .network_dialog
                .as_ref()
                .map(|dialog| dialog.focus.clone()),
            Self::NetworkForce => app
                .network_force_confirmation
                .as_ref()
                .map(|c| c.focus.clone()),
            Self::RemoteLogin => app.remote_login.as_ref().map(|login| login.initial.clone()),
            Self::ArchivePassword => app
                .archive_password
                .as_ref()
                .map(|prompt| prompt.field.input.read(cx).focus_handle.clone()),
            Self::VolumePassword => app
                .volume_password
                .as_ref()
                .map(|prompt| prompt.field.input.read(cx).focus_handle.clone()),
            Self::OpenWith => app
                .open_with
                .as_ref()
                .map(|prompt| prompt.input.read(cx).focus_handle.clone()),
            Self::TrashDelete => app
                .pending_trash_delete
                .as_ref()
                .map(|p| p.default_focus().clone()),
            Self::SettingsConfirmation => {
                app.settings_confirmation.as_ref().map(|c| c.focus.clone())
            }
            Self::QuitConfirmation => app.quit_confirmation.as_ref().map(|c| c.focus.clone()),
            Self::FailedItem => app
                .failed_items
                .front()
                .map(|prompt| prompt.default_focus().clone()),
            Self::Administrator => app
                .administrator_prompts
                .front()
                .map(|prompt| prompt.confirm.clone()),
            // Cancel first: a program started by mistake cannot be taken back.
            Self::RunProgram => app.run_program.as_ref().map(|p| p.cancel.clone()),
            // Opening is not destructive: Enter does what was asked, as in GNOME and Windows.
            Self::OpenMany => app.open_many.as_ref().map(|c| c.confirm_focus.clone()),
            // The usage first, as it sets the fields under it.
            Self::Format => app.format_prompt.as_ref().map(|prompt| {
                prompt.controls[crate::app::drive_format::FormatMenu::Usage.index()].clone()
            }),
            _ => None,
        }
    }

    /// Title-bar close and Alt+F4. A busy operation refuses to close.
    pub(super) fn request_fixed_close(
        self,
        app: &mut OxydeApp,
        window: &mut Window,
        cx: &mut Context<OxydeApp>,
    ) -> bool {
        match self {
            Self::Rename => {
                if app.rename_pending {
                    return false;
                }
                app.cancel_rename(cx);
            }
            Self::Network => {
                if app
                    .network_dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.busy)
                {
                    return false;
                }
                app.cancel_network_dialog(window, cx);
            }
            Self::NetworkForce => app.resolve_network_force(false, window, cx),
            Self::RemoteLogin => app.answer_remote_login(true, window, cx),
            Self::ArchivePassword => app.answer_archive_password(true, window, cx),
            Self::VolumePassword => app.answer_volume_password(true, window, cx),
            Self::OpenWith => app.answer_open_with(false, cx),
            Self::TrashDelete => app.pending_trash_delete = None,
            Self::SettingsConfirmation => app.resolve_settings_confirmation(false, window, cx),
            Self::Notice => app.dismiss_notice(),
            Self::Administrator => app.answer_administrator(false, cx),
            // Closing it keeps Oxyde open; once cancelling, it stays until the end.
            Self::QuitConfirmation => {
                if app
                    .quit_confirmation
                    .as_ref()
                    .is_some_and(|confirmation| confirmation.cancelling)
                {
                    return false;
                }
                app.resolve_quit_confirmation(false, window, cx);
            }
            Self::OpenMany => app.resolve_open_many(false, window, cx),
            Self::Format => app.cancel_format_prompt(cx),
            Self::RunProgram => {
                app.answer_run_program(crate::app::run_program::RunAnswer::Cancel, cx)
            }
            Self::Trash | Self::Conflict | Self::FailedItem => {}
        }
        cx.notify();
        true
    }

    /// Drop the request when its window cannot be created.
    pub(super) fn discard_fixed(self, app: &mut OxydeApp, cx: &mut Context<OxydeApp>) {
        match self {
            Self::Rename => app.cancel_rename(cx),
            Self::Network => app.network_dialog = None,
            Self::NetworkForce => app.network_force_confirmation = None,
            Self::RemoteLogin => app.dismiss_remote_login(),
            Self::ArchivePassword => app.dismiss_archive_password(cx),
            Self::VolumePassword => app.dismiss_volume_password(),
            Self::OpenWith => app.open_with = None,
            Self::TrashDelete => app.pending_trash_delete = None,
            Self::SettingsConfirmation => app.settings_confirmation = None,
            Self::Notice => app.dismiss_notice(),
            Self::FailedItem => {
                if let Some((question, _)) = self.question(app) {
                    app.cancel_question(&question, cx);
                }
            }
            Self::Administrator => app.answer_administrator(false, cx),
            Self::QuitConfirmation => app.quit_confirmation = None,
            Self::OpenMany => app.open_many = None,
            Self::Format => app.format_prompt = None,
            Self::RunProgram => app.run_program = None,
            Self::Trash | Self::Conflict => {}
        }
    }

    pub(super) fn render_fixed(
        self,
        app: &mut OxydeApp,
        owner: Entity<OxydeApp>,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<OxydeApp>,
    ) -> AnyElement {
        use crate::components::{
            network_dialog, open_with_dialog, password_dialog, remote_login_dialog, rename_dialog,
            settings,
        };
        match self {
            Self::Rename => {
                rename_dialog::render_rename_dialog(app, owner, window, cx).into_any_element()
            }
            Self::Network => {
                network_dialog::render_network_dialog(app, owner, window, cx).into_any_element()
            }
            Self::NetworkForce => {
                network_dialog::render_force_confirmation(app, owner, window, cx).into_any_element()
            }
            Self::RemoteLogin => {
                remote_login_dialog::render_remote_login_dialog(app, owner, window, cx)
                    .into_any_element()
            }
            Self::ArchivePassword => {
                password_dialog::render_archive_password(app, owner, window, cx)
            }
            Self::VolumePassword => password_dialog::render_volume_password(app, owner, window, cx),
            Self::OpenWith => {
                open_with_dialog::render_open_with_dialog(app, owner, window, cx).into_any_element()
            }
            Self::TrashDelete => {
                super::super::trash_settings::render_delete_confirmation(app, owner, window, cx)
                    .into_any_element()
            }
            Self::SettingsConfirmation => {
                settings::render_settings_confirmation(app, owner, window, cx).into_any_element()
            }
            Self::Notice => render_notice(app, owner, focus, window, cx).into_any_element(),
            Self::FailedItem => {
                crate::components::failed_item_dialog::render(app, owner, cx).into_any_element()
            }
            Self::Administrator => {
                crate::components::administrator_dialog::render(app, owner, cx).into_any_element()
            }
            Self::QuitConfirmation => {
                crate::components::quit_confirmation::render(app, owner, window, cx)
                    .into_any_element()
            }
            Self::RunProgram => {
                crate::components::run_program_dialog::render(app, owner, cx).into_any_element()
            }
            Self::OpenMany => {
                crate::components::open_many_confirmation::render(app, owner, window, cx)
                    .into_any_element()
            }
            Self::Format => {
                crate::components::format_dialog::render(app, owner, window, cx).into_any_element()
            }
            Self::Trash | Self::Conflict => div().into_any_element(),
        }
    }
}
