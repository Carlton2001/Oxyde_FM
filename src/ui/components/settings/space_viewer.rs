//! What Space opens the selected item in: the Viewer's own window, a quick previewer
//! found installed, which comes and goes with it, or an application the user added,
//! typed or browsed for, to switch between them. The explanation is shown rather than
//! left to a tooltip, as the integration options' are.
use crate::ui::app::OxydeApp;
use crate::ui::components::input::{
    field_button_icon, field_frame, field_option, FieldEdge, InputAppearance, TextInput,
    TextInputOptions,
};
use crate::ui::components::popup::keyboard;
use crate::ui::components::select_menu;
use crate::ui::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

pub(super) fn space_viewer_choices(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let theme = *cx.theme();
    let installed = view.installed_viewer_applications().to_vec();
    let added = view.added_viewer_applications();
    let own_handle = handle.clone();
    let mut rows = vec![super::controls::choice(
        "settings-space-viewer-own",
        cx.i18n().text(Message::SettingsSpaceViewerOwn),
        view.viewer_application_is_own(),
        theme,
        move |cx| own_handle.update(cx, |view, cx| view.set_viewer_application(None, cx)),
    )
    .into_any_element()];
    // The previewers found first, which leave only with their uninstallation.
    let applications = installed
        .into_iter()
        .map(|application| (application, false))
        .chain(added.into_iter().map(|application| (application, true)));
    for (index, (application, removable)) in applications.enumerate() {
        let chosen = view.is_viewer_application(&application);
        rows.push(application_row(
            index,
            application,
            chosen,
            removable,
            handle.clone(),
            theme,
            cx,
        ));
    }
    rows.push(add_field(view, handle, window, cx));
    rows.push(
        div()
            .px(rems(0.5))
            .pt(rems(0.375))
            .pb(rems(0.25))
            .text_size(rems(0.75))
            .text_color(theme.text_muted)
            .child(cx.i18n().text(Message::SettingsSpaceViewerDescription))
            .into_any_element(),
    );
    rows
}

/// An application offered for Space, a click giving it Space, and for one the user
/// added, a button taking it out of the list.
fn application_row(
    index: usize,
    application: String,
    chosen: bool,
    removable: bool,
    handle: Entity<OxydeApp>,
    theme: OxydeTheme,
    cx: &App,
) -> AnyElement {
    let remove = removable.then(|| {
        let removed = application.clone();
        let remove_handle = handle.clone();
        row_button(
            ("settings-space-viewer-remove", index),
            "icons/x.svg",
            Message::SettingsSpaceViewerRemove,
            theme,
            cx,
        )
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            // The press stays on the button: it does not choose the row.
            cx.stop_propagation();
            remove_handle.update(cx, |view, cx| view.remove_viewer_application(&removed, cx));
        })
    });
    let name = application_name(("settings-space-viewer-name", index), &application);
    let select: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |_, cx| {
        let application = application.clone();
        handle.update(cx, |view, cx| {
            view.set_viewer_application(Some(application), cx)
        });
    });
    let click = select.clone();
    let row = select_menu::choice(
        div().id(("settings-space-viewer-application", index)),
        theme,
        chosen,
        true,
    )
    .when(removable, |row| row.pr(rems(0.125)))
    .child(name)
    .children(remove)
    .on_mouse_down(MouseButton::Left, move |_, window, cx| click(window, cx));
    keyboard::item(row, select, None, None).into_any_element()
}

/// An application's name, its whole path in the tooltip.
fn application_name(id: impl Into<ElementId>, application: &str) -> Stateful<Div> {
    let path = oxyde_core::utils::path_text::decode(application);
    let name = oxyde_config::models::config::viewer_application_name(application);
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .truncate()
        .fixed_tooltip(Tooltip::text(path.display().to_string()))
        .child(name)
}

/// The small button ending an application's row.
fn row_button(
    id: impl Into<ElementId>,
    icon: &'static str,
    tooltip: Message,
    theme: OxydeTheme,
    cx: &App,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .size(rems(1.5))
        .rounded(rems(0.25))
        .flex()
        .items_center()
        .justify_center()
        .hover(move |style| style.bg(theme.control_hover))
        .native_tooltip(Tooltip::text(cx.i18n().text(tooltip)))
        .child(
            svg()
                .path(icon)
                .size(rems(0.875))
                .text_color(theme.text_muted),
        )
}

/// The field adding an application: its path typed, completed folder by folder and
/// submitted with Enter or the arrow, or browsed for from the button at its left.
fn add_field(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = *cx.theme();
    let placeholder = cx.i18n().text(Message::SettingsSpaceViewerPath);
    let (show_hidden, show_system) = (view.show_hidden, view.show_system);
    let owner = handle.downgrade();
    let input = window.use_keyed_state("settings-space-viewer-input", cx, |window, cx| {
        let entity = cx.weak_entity();
        let (submit, menu) = (owner.clone(), owner);
        TextInput::new(
            cx,
            placeholder.clone(),
            String::new(),
            |_, _, _| {},
            move |_, cx| {
                // Enter arrives while the field is being updated: read it once it is done.
                let (submit, entity) = (submit.clone(), entity.clone());
                cx.defer(move |cx| {
                    if let Some(input) = entity.upgrade() {
                        let _ = submit
                            .update(cx, |view, cx| view.add_typed_viewer_application(input, cx));
                    }
                });
            },
            |_, _| {},
            move |input, selected, point, window, cx| {
                let _ = menu.update(cx, |view, cx| {
                    view.open_text_context_menu(input, selected, point, window, cx)
                });
            },
            TextInputOptions {
                appearance: InputAppearance::Embedded,
                ..Default::default()
            },
            window,
        )
        .with_path_submit(show_hidden, show_system)
    });
    input.update(cx, |input, cx| {
        input.set_placeholder(placeholder, cx);
        input.set_path_visibility(show_hidden, show_system, cx);
    });
    // Set apart from the text as the other buttons at the start of a field.
    let browse = field_option(
        "settings-space-viewer-browse",
        FieldEdge::Leading,
        false,
        &theme,
    )
    .native_tooltip(Tooltip::text(
        cx.i18n().text(Message::SettingsSpaceViewerBrowse),
    ))
    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
        cx.stop_propagation();
        let handle = handle.clone();
        crate::ui::components::popup::with_owner(window, cx, move |window, cx| {
            handle.update(cx, |view, cx| view.choose_viewer_application(window, cx))
        });
    })
    .child(field_button_icon("icons/folder-open.svg", false, &theme));
    let refused = input.read(cx).is_invalid();
    let field = field_frame(&input, window, cx)
        .w_full()
        .mt(rems(0.25))
        .child(browse)
        .child(div().flex_1().min_w_0().h_full().child(input));
    if !refused {
        return field.into_any_element();
    }
    // A path naming no file shakes the field, as the path bar does.
    field
        .with_animation(
            SharedString::from(format!(
                "settings-space-viewer-shake-{}",
                view.viewer_application_shake
            )),
            Animation::new(std::time::Duration::from_millis(300)),
            |field, delta| {
                let amplitude = (1.0 - delta) * crate::ui::scale::logical(8.0);
                let offset = (delta * std::f32::consts::PI * 6.0).sin() * amplitude;
                field.relative().left(px(offset))
            },
        )
        .into_any_element()
}
