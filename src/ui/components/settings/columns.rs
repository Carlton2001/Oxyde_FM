//! The pane's column: what Oxyde shows, then how it works.
use super::controls::{
    picker, scale_row, search_limit_row, section, separator, toggle_row, window_row, Toggle,
};
use super::data_actions::data_action_row;
use super::measure::Trailing;
use super::unfolded::{take, Unfolded};
use super::SettingsPicker;
use crate::ui::app::{OxydeApp, SettingsDataAction};
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// The column's rows, for its width: every row any system may show.
pub(super) fn rows(cx: &App) -> Vec<(Message, Trailing)> {
    let scale = super::controls::scale_value(crate::ui::scale::MAX_REM_SIZE, cx);
    let mut rows = vec![
        (Message::SettingsTheme, Trailing::Icon),
        (Message::SettingsScale, Trailing::Stepper(scale)),
        (Message::SettingsSpaceViewer, Trailing::Icon),
    ];
    rows.extend(
        [
            Message::SettingsWindowsIcons,
            Message::SettingsGridThumbnails,
            Message::SettingsHidden,
            Message::SettingsSystem,
            Message::SettingsPreviews,
            Message::SettingsActionBar,
            Message::SettingsCheckboxes,
            Message::SettingsPermissionsColumn,
            Message::SettingsPathTracking,
            Message::SettingsCloudRoots,
            Message::SettingsNetwork,
        ]
        .map(|label| (label, Trailing::Toggle)),
    );
    let limit = oxyde_config::models::preferences::MAX_SEARCH_LIMIT.to_string();
    rows.extend([
        (Message::SettingsLanguage, Trailing::Icon),
        (Message::SettingsDateFormat, Trailing::Icon),
        (Message::Compression, Trailing::Icon),
        (Message::SettingsTurbo, Trailing::Toggle),
        (
            Message::SettingsSearchLimit,
            Trailing::Stepper(limit.into()),
        ),
        (Message::SettingsSystemIntegration, Trailing::Icon),
        (Message::SettingsClearCache, Trailing::Nothing),
        (Message::SettingsCacheClearing, Trailing::Nothing),
        (Message::SettingsResetPreferences, Trailing::Nothing),
    ]);
    rows
}

/// Appearance, files and sidebar.
pub(super) fn display_groups(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    unfolded: &mut Unfolded,
    cx: &App,
) -> impl IntoElement {
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let toggle = |toggle: Toggle, on_toggle: fn(&mut OxydeApp, &mut Context<OxydeApp>)| {
        toggle_row(toggle, handle.clone(), cx, on_toggle)
    };
    div()
        .flex()
        .flex_col()
        .child(section(i18n.text(Message::SettingsAppearance), theme))
        .child({
            let handle = handle.clone();
            window_row(
                "settings-theme-window",
                "icons/palette.svg",
                i18n.text(Message::SettingsTheme),
                theme,
                move |window, cx| {
                    crate::ui::components::popup::with_owner(window, cx, |window, cx| {
                        handle.update(cx, |view, cx| view.open_theme_window(window, cx))
                    })
                },
            )
        })
        .child(scale_row(view, handle.clone(), cx))
        .when(cfg!(target_os = "windows"), |column| {
            column.child(toggle(
                Toggle {
                    id: "toggle-windows-icons",
                    icon: "icons/app-window.svg",
                    label: Message::SettingsWindowsIcons,
                    description: Message::SettingsWindowsIconsDescription,
                    hint: None,
                    value: view.use_system_icons(),
                },
                |view, cx| view.toggle_system_icons(cx),
            ))
        })
        .child(toggle(
            Toggle {
                id: "toggle-grid-thumbnails",
                icon: "icons/layout-grid.svg",
                label: Message::SettingsGridThumbnails,
                description: Message::SettingsGridThumbnailsDescription,
                hint: None,
                value: view.show_grid_thumbnails,
            },
            |view, cx| {
                view.show_grid_thumbnails = !view.show_grid_thumbnails;
                view.save_preferences(cx);
            },
        ))
        .child(toggle(
            Toggle {
                id: "toggle-action-bar",
                icon: "icons/panel-top.svg",
                label: Message::SettingsActionBar,
                description: Message::SettingsActionBarDescription,
                hint: None,
                value: view.show_action_bar(),
            },
            |view, cx| view.toggle_action_bar(cx),
        ))
        .when(view.show_action_bar(), |column| {
            column.child(action_bar_sizes(view, handle.clone(), cx))
        })
        .child(separator(theme))
        .child(section(i18n.text(Message::SettingsFiles), theme))
        .child(toggle(
            Toggle {
                id: "toggle-hidden",
                icon: "icons/eye-off.svg",
                label: Message::SettingsHidden,
                description: Message::SettingsHiddenDescription,
                hint: None,
                value: view.show_hidden,
            },
            |view, cx| view.toggle_hidden_files(cx),
        ))
        .when(
            crate::ui::platform::platform().has_system_file_attribute(),
            |column| {
                column.child(toggle(
                    Toggle {
                        id: "toggle-system",
                        icon: "icons/shield.svg",
                        label: Message::SettingsSystem,
                        description: Message::SettingsSystemDescription,
                        hint: None,
                        value: view.show_system,
                    },
                    |view, cx| {
                        view.show_system = !view.show_system;
                        view.refresh_all_tabs(cx);
                        view.save_preferences(cx);
                    },
                ))
            },
        )
        .child(toggle(
            Toggle {
                id: "toggle-media",
                icon: "icons/image.svg",
                label: Message::SettingsPreviews,
                description: Message::SettingsPreviewsDescription,
                hint: None,
                value: view.show_media_previews,
            },
            |view, cx| {
                view.show_media_previews = !view.show_media_previews;
                view.save_preferences(cx);
            },
        ))
        .child(picker(
            view,
            handle.clone(),
            SettingsPicker::SpaceViewer,
            "settings-space-viewer-picker",
            "icons/eye.svg",
            i18n.text(Message::SettingsSpaceViewer),
            take(unfolded, SettingsPicker::SpaceViewer),
            theme,
        ))
        .child(toggle(
            Toggle {
                id: "toggle-selection-checkboxes",
                icon: "icons/square-check.svg",
                label: Message::SettingsCheckboxes,
                description: Message::SettingsCheckboxesDescription,
                hint: None,
                value: view.show_checkboxes(),
            },
            |view, cx| view.toggle_checkboxes(cx),
        ))
        .when(cfg!(unix), |column| {
            column.child(toggle(
                Toggle {
                    id: "toggle-permissions-column",
                    icon: "icons/key.svg",
                    label: Message::SettingsPermissionsColumn,
                    description: Message::SettingsPermissionsColumnDescription,
                    hint: None,
                    value: view.show_permissions_column(),
                },
                |view, cx| view.toggle_permissions_column(cx),
            ))
        })
        .child(separator(theme))
        .child(section(i18n.text(Message::SettingsSidebar), theme))
        .child(toggle(
            Toggle {
                id: "toggle-path-tracking",
                icon: "icons/folder-tree.svg",
                label: Message::SettingsPathTracking,
                description: Message::SettingsPathTrackingDescription,
                hint: None,
                value: view.follows_active_path(),
            },
            |view, cx| view.toggle_path_tracking(cx),
        ))
        .when(view.has_cloud_roots, |column| {
            column.child(toggle(
                Toggle {
                    id: "toggle-onedrive",
                    icon: "icons/cloudy.svg",
                    label: Message::SettingsCloudRoots,
                    description: Message::SettingsCloudRootsDescription,
                    hint: None,
                    value: view.show_cloud_roots(),
                },
                |view, cx| view.toggle_cloud_roots(cx),
            ))
        })
        .child(toggle(
            Toggle {
                id: "toggle-network",
                icon: "icons/globe.svg",
                label: Message::SettingsNetwork,
                description: Message::SettingsNetworkDescription,
                hint: None,
                value: view.show_network(),
            },
            |view, cx| view.toggle_network(cx),
        ))
}

/// Region and language, performance, system, data and about.
pub(super) fn working_groups(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    unfolded: &mut Unfolded,
    cx: &App,
) -> impl IntoElement {
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let mut picker_row = |kind, id, icon, label| {
        picker(
            view,
            handle.clone(),
            kind,
            id,
            icon,
            i18n.text(label),
            take(unfolded, kind),
            theme,
        )
    };
    div()
        .flex()
        .flex_col()
        .child(section(i18n.text(Message::SettingsRegionLanguage), theme))
        .child(picker_row(
            SettingsPicker::Language,
            "settings-language-picker",
            "icons/languages.svg",
            Message::SettingsLanguage,
        ))
        .child(picker_row(
            SettingsPicker::Date,
            "settings-date-picker",
            "icons/calendar-days.svg",
            Message::SettingsDateFormat,
        ))
        .child(separator(theme))
        .child(section(i18n.text(Message::SettingsPerformance), theme))
        .child(picker_row(
            SettingsPicker::Compression,
            "settings-compression-picker",
            "icons/archive.svg",
            Message::Compression,
        ))
        .child(toggle_row(
            Toggle {
                id: "toggle-default-turbo",
                icon: "icons/zap.svg",
                label: Message::SettingsTurbo,
                description: Message::SettingsTurboDescription,
                hint: Some(Message::SettingsTurboHint),
                value: view.default_turbo_mode(),
            },
            handle.clone(),
            cx,
            |view, cx| view.toggle_default_turbo(cx),
        ))
        .child(search_limit_row(view, handle.clone(), cx))
        .when(super::integration::available(view), |column| {
            column
                .child(separator(theme))
                .child(section(i18n.text(Message::SettingsSystemSection), theme))
                .child(picker_row(
                    SettingsPicker::Integration,
                    "settings-integration-picker",
                    "icons/monitor.svg",
                    Message::SettingsSystemIntegration,
                ))
        })
        .child(separator(theme))
        .child(section(i18n.text(Message::SettingsData), theme))
        .child(data_action_row(
            handle.clone(),
            SettingsDataAction::ClearCache,
            "settings-clear-cache",
            "icons/trash.svg",
            i18n.text(if view.clearing_cache {
                Message::SettingsCacheClearing
            } else {
                Message::SettingsClearCache
            }),
            !view.clearing_cache,
            theme,
        ))
        .child(data_action_row(
            handle.clone(),
            SettingsDataAction::ResetPreferences,
            "settings-reset-preferences",
            "icons/list-restart.svg",
            i18n.text(Message::SettingsResetPreferences),
            true,
            theme,
        ))
        .child(separator(theme))
        .child(section(i18n.text(Message::SettingsAbout), theme))
        .child(super::about::about(view, handle.clone(), cx))
}

/// The actions bar's size, under its switch while it shows: one choice among three,
/// aligned with the rows' labels.
fn action_bar_sizes(view: &OxydeApp, handle: Entity<OxydeApp>, cx: &App) -> impl IntoElement {
    use crate::ui::app::action_bar::ActionBarSize;
    use crate::ui::elements::segmented::{segment, segmented, SegmentPlace};
    let theme = *cx.theme();
    let current = view.action_bar_size();
    let mut sizes = segmented("action-bar-sizes", None, theme)
        .flex_1()
        .min_w_0();
    for (index, size) in ActionBarSize::ALL.into_iter().enumerate() {
        let key_handle = handle.clone();
        let key_action = std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
            key_handle.update(cx, |view, cx| view.set_action_bar_size(size, cx));
        });
        let handle = handle.clone();
        let option = segment(
            SharedString::from(format!("action-bar-size-{index}")),
            current == size,
            true,
            theme,
        )
        .place(index, ActionBarSize::ALL.len())
        .flex_1()
        .px(rems(0.375))
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(cx.i18n().text(size.label())),
        )
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            handle.update(cx, |view, cx| view.set_action_bar_size(size, cx));
        });
        sizes = sizes.child(crate::ui::components::popup::keyboard::item(
            option, key_action, None, None,
        ));
    }
    // The row's padding, icon and gap.
    div()
        .flex()
        .pl(rems(0.375 + 0.875 + 0.5))
        .pr(rems(0.375))
        .child(sizes)
}
