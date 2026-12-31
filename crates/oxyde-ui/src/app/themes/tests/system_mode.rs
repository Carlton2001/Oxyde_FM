use crate::app::headless_tests::with_app;
use crate::theme::{OxydeTheme, ThemeChoice, ThemeContext, ThemeId};

fn builtin(id: ThemeId) -> ThemeChoice {
    ThemeChoice::Builtin(id)
}

#[test]
fn the_systems_mode_changes_the_theme_and_a_late_answer_does_not_undo_it() {
    with_app(|app, cx| {
        app.system_mode_changed(Some(false), cx);
        assert_eq!(*app.theme_selection.shown(), builtin(ThemeId::Light));
        assert_eq!(cx.theme().background, OxydeTheme::light().background);
        app.learn_system_mode(Some(true), cx);
        assert_eq!(*app.theme_selection.shown(), builtin(ThemeId::Light));
    });
}

#[test]
fn the_other_modes_theme_shows_until_the_theme_window_closes() {
    with_app(|app, cx| {
        app.learn_system_mode(Some(true), cx);
        app.choose_theme(builtin(ThemeId::OneLight), cx);
        let previewed = OxydeTheme::for_id(ThemeId::OneLight).background;
        assert_eq!(cx.theme().background, previewed);
        // Leaving the editor of a draft comes back to the preview.
        app.preview_theme(OxydeTheme::light(), cx);
        app.apply_theme(cx);
        assert_eq!(cx.theme().background, previewed);
        app.end_theme_preview(cx);
        assert_eq!(cx.theme().background, OxydeTheme::dark().background);
    });
}

#[test]
fn a_theme_being_edited_stays_in_view_until_its_editor_closes() {
    with_app(|app, cx| {
        app.learn_system_mode(Some(false), cx);
        let edited = OxydeTheme::for_id(ThemeId::OneLight);
        app.preview_theme(edited, cx);
        app.system_mode_changed(Some(true), cx);
        assert_eq!(cx.theme().background, edited.background);
        app.apply_theme(cx);
        assert_eq!(cx.theme().background, OxydeTheme::dark().background);
    });
}
