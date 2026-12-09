//! What Space opens the selected item in: the Viewer's own window, or an application
//! the user chose, named by its file. The explanation is shown rather than left to a
//! tooltip, as the integration options' are.
use crate::ui::app::OxydeApp;
use crate::ui::components::popup::keyboard;
use crate::ui::components::select_menu;
use crate::ui::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

pub(super) fn space_viewer_choices(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    cx: &App,
) -> Vec<AnyElement> {
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let application = view.viewer_application();
    let own_handle = handle.clone();
    let mut rows = vec![super::controls::choice(
        "settings-space-viewer-own",
        i18n.text(Message::SettingsSpaceViewerOwn),
        application.is_none(),
        theme,
        move |cx| own_handle.update(cx, |view, cx| view.set_viewer_application(None, cx)),
    )
    .into_any_element()];
    if let Some(application) = application {
        let path = oxyde_lib::utils::path_text::decode(application);
        // Its name without the extension, its whole path in the tooltip.
        let name = path
            .file_stem()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let row = select_menu::choice(
            div().id("settings-space-viewer-application"),
            theme,
            true,
            true,
        )
        .fixed_tooltip(Tooltip::text(path.display().to_string()))
        .child(div().flex_1().min_w_0().truncate().child(name));
        rows.push(keyboard::item(row, Rc::new(|_, _| {}), None, None).into_any_element());
    }
    let choose: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |window, cx| {
        let handle = handle.clone();
        crate::ui::components::popup::with_owner(window, cx, move |window, cx| {
            handle.update(cx, |view, cx| view.choose_viewer_application(window, cx))
        });
    });
    let click = choose.clone();
    let row = select_menu::choice(div().id("settings-space-viewer-choose"), theme, false, true)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(i18n.text(Message::SettingsSpaceViewerChoose)),
        )
        .on_mouse_down(MouseButton::Left, move |_, window, cx| click(window, cx));
    rows.push(keyboard::item(row, choose, None, None).into_any_element());
    rows.push(
        div()
            .px(rems(0.5))
            .pt(rems(0.375))
            .pb(rems(0.25))
            .text_size(rems(0.75))
            .text_color(theme.text_muted)
            .child(i18n.text(Message::SettingsSpaceViewerDescription))
            .into_any_element(),
    );
    rows
}
