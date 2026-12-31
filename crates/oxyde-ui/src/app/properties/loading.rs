use super::PropertiesWindow;
use crate::app::ToastKind;
use crate::i18n::Message;
use gpui::*;
use oxyde_platform_api::models::{FileProperties, FolderSizeResult};

fn show_size(properties: &mut FileProperties, size: FolderSizeResult) {
    properties.size = size.size;
    properties.files_count = Some(size.files_count);
    properties.folders_count = Some(size.folders_count);
    properties.is_calculated = true;
}

impl PropertiesWindow {
    /// `measured` is the size of a folder that the main window keeps up to date.
    pub(super) fn load(
        &mut self,
        path: String,
        measured: Option<FolderSizeResult>,
        cx: &mut Context<Self>,
    ) {
        let revision = 0;
        let cancellation = self.cancellation.clone();
        let language = crate::i18n::I18nContext::i18n(&**cx).language();
        self._calculation = Some(cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                let mut properties = oxyde_archive::commands::io::get_file_properties(path)?;
                // A link keeps its own label; a broken one has no type to read.
                if properties.link_target.is_none() {
                    properties.mime_type = oxyde_archive::commands::io::describe_mime_type(
                        &properties.path,
                        properties.is_dir,
                        language.as_str(),
                    );
                }
                Ok::<_, oxyde_core::models::CommandError>((
                    properties,
                    oxyde_archive::commands::io::enclosed_defaults(),
                ))
            })
            .await;
            let scan = this
                .update(cx, |this, cx| {
                    let dialog = this
                        .properties_dialog
                        .as_mut()
                        .filter(|dialog| dialog.revision == revision)?;
                    let scan = match result {
                        Ok(Ok((mut properties, enclosed_defaults))) => {
                            // A link is never measured, nor its target walked.
                            let measurable = properties.is_dir
                                && !properties.is_calculated
                                && dialog.drive.is_none()
                                && properties.link_target.is_none();
                            let scan = match measured {
                                Some(size) if measurable => {
                                    show_size(&mut properties, size);
                                    None
                                }
                                _ => measurable.then(|| properties.path.clone()),
                            };
                            dialog.calculating = scan.is_some();
                            dialog.permissions =
                                properties.permissions.clone().and_then(|loaded| {
                                    let item = super::permissions::Item {
                                        path: properties.path.clone(),
                                        loaded,
                                    };
                                    super::permissions::PermissionsEdit::new(
                                        vec![item],
                                        enclosed_defaults,
                                    )
                                });
                            dialog.properties = Some(properties);
                            scan
                        }
                        Ok(Err(error)) => {
                            dialog.error = Some(error.to_string());
                            None
                        }
                        Err(error) => {
                            dialog.error = Some(error.to_string());
                            None
                        }
                    };
                    cx.notify();
                    scan
                })
                .ok()
                .flatten();
            if let Some(path) = scan {
                let result = oxyde_archive::commands::io::calculate_folder_size_cancellable(
                    path,
                    cancellation,
                )
                .await;
                let _ = this.update(cx, |this, cx| {
                    let Some(dialog) = this
                        .properties_dialog
                        .as_mut()
                        .filter(|dialog| dialog.revision == revision)
                    else {
                        return;
                    };
                    dialog.calculating = false;
                    match result {
                        Ok(size) => {
                            if let Some(properties) = &mut dialog.properties {
                                show_size(properties, size);
                            }
                        }
                        Err(error) => dialog.error = Some(error.to_string()),
                    }
                    cx.notify();
                });
            }
        }));
    }

    pub(crate) fn close_file_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .properties_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.saving)
        {
            return;
        }
        self.properties_dialog = None;
        let owner_window = self.owner_window;
        // Return activation to the owner before destroying its active owned
        // window, rather than leaving Windows to choose another application.
        cx.defer(move |cx| {
            let _ = owner_window.update(cx, |_, window, _| window.activate_window());
        });
        {
            crate::components::tool_window::close_transients(window, cx);
            window.remove_window()
        };
        cx.notify();
    }

    pub(super) fn system_file_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &self.properties_dialog else {
            return;
        };
        if dialog.saving {
            return;
        }
        let paths = dialog.paths.clone();
        self.close_file_properties(window, cx);
        // The native dialog outlives this GPUI view, including for selections.
        // This window is closed: the one it came from tells a failure.
        let (owner, origin) = (self.owner.clone(), self.owner_window.window_id());
        cx.spawn(async move |_, cx| {
            let result = tokio::task::spawn_blocking(move || {
                crate::platform::platform().show_selection_properties(&paths)
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            if let Err(error) = result {
                log::error!("Cannot open system properties: {error}");
                let _ = owner.update(cx, |app, cx| {
                    app.reporting_from(Some(origin), |app| {
                        app.toast(ToastKind::Error, Message::ToastFailed, error, 0, cx)
                    })
                });
            }
        })
        .detach();
    }
}
