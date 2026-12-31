use super::*;

const PALE: [u32; 6] = [0xf0f0f0, 0xffffff, 0xeeeeee, 0xffffff, 0x202020, 0x3050f0];
const DEEP: [u32; 6] = [0x101010, 0x202020, 0x080808, 0x181818, 0xe0e0e0, 0x3080ff];

fn builtin(id: ThemeId) -> ThemeChoice {
    ThemeChoice::Builtin(id)
}

/// `colors` on a base of the other brightness, which must not decide.
fn custom(id: &str, base: ThemeId, colors: [u32; 6]) -> CustomTheme {
    CustomTheme::new(id.into(), "Mine".into(), base, colors)
}

#[test]
fn a_first_launch_takes_oxydes_theme_of_the_systems_mode() {
    let config = AppConfig::default();
    let shown = |dark| ThemeSelection::from_config(&config, dark).shown().clone();
    assert_eq!(shown(Some(false)), builtin(ThemeId::Light));
    assert_eq!(shown(Some(true)), builtin(ThemeId::Dark));
    assert_eq!(shown(None), builtin(ThemeId::Dark));
}

#[test]
fn a_kept_theme_ignores_the_system_until_asked_to_follow() {
    let config = AppConfig {
        theme: "github-light".into(),
        theme_follows_system: false,
        ..Default::default()
    };
    let mut selection = ThemeSelection::from_config(&config, Some(true));
    assert_eq!(*selection.shown(), builtin(ThemeId::GithubLight));
    selection.set_follows_system(true);
    assert_eq!(*selection.shown(), builtin(ThemeId::Dark));
    // The theme it had stays the light mode's.
    selection.set_system_dark(Some(false));
    assert_eq!(*selection.shown(), builtin(ThemeId::GithubLight));
    // Turned off, nothing changes in view.
    selection.set_follows_system(false);
    selection.set_system_dark(Some(true));
    assert_eq!(*selection.shown(), builtin(ThemeId::GithubLight));
}

#[test]
fn choosing_the_other_modes_theme_waits_for_that_mode() {
    let mut selection = ThemeSelection::from_config(&AppConfig::default(), Some(true));
    selection.choose(builtin(ThemeId::OneLight), &[]);
    assert_eq!(*selection.shown(), builtin(ThemeId::Dark));
    assert_eq!(*selection.in_view(), builtin(ThemeId::OneLight));
    assert!(selection.selects(&builtin(ThemeId::OneLight)));
    assert!(selection.selects(&builtin(ThemeId::Dark)));
    selection.set_system_dark(Some(false));
    assert_eq!(*selection.shown(), builtin(ThemeId::OneLight));
}

#[test]
fn the_other_modes_theme_is_previewed_and_never_saved_as_shown() {
    let previewing = || {
        let mut selection = ThemeSelection::from_config(&AppConfig::default(), Some(true));
        selection.choose(builtin(ThemeId::OneLight), &[]);
        assert!(selection.previews_other_mode());
        selection
    };
    let mut config = AppConfig::default();
    previewing().write_to(&mut config);
    assert_eq!(config.theme, builtin(ThemeId::Dark).to_config());

    let mut selection = previewing();
    selection.end_preview();
    assert_eq!(*selection.in_view(), builtin(ThemeId::Dark));
    // The theme already chosen for the other mode can be seen again, and left for the
    // one of the system's mode.
    selection.choose(builtin(ThemeId::OneLight), &[]);
    assert_eq!(*selection.in_view(), builtin(ThemeId::OneLight));
    selection.choose(builtin(ThemeId::Dark), &[]);
    assert!(!selection.previews_other_mode());
    assert_eq!(*selection.in_view(), builtin(ThemeId::Dark));

    // The system joins the mode previewed.
    let mut selection = previewing();
    selection.set_system_dark(Some(false));
    assert!(!selection.previews_other_mode());
    assert_eq!(*selection.in_view(), builtin(ThemeId::OneLight));

    // Turned off, the theme in view stays.
    let mut selection = previewing();
    selection.set_follows_system(false);
    assert_eq!(*selection.shown(), builtin(ThemeId::OneLight));
}

#[test]
fn without_a_mode_to_follow_one_theme_is_in_use_and_the_wish_is_kept() {
    let mut selection = ThemeSelection::from_config(&AppConfig::default(), None);
    assert!(!selection.can_follow_system() && !selection.follows_system());
    selection.choose(builtin(ThemeId::OneLight), &[]);
    assert_eq!(*selection.shown(), builtin(ThemeId::OneLight));
    assert!(!selection.selects(&builtin(ThemeId::Dark)));
    let mut config = AppConfig::default();
    selection.write_to(&mut config);
    assert!(config.theme_follows_system);

    selection.set_system_dark(Some(true));
    assert!(selection.follows_system());
    assert_eq!(*selection.shown(), builtin(ThemeId::Dark));
    selection.set_system_dark(Some(false));
    assert_eq!(*selection.shown(), builtin(ThemeId::OneLight));
}

#[test]
fn the_selection_survives_the_configuration() {
    let mut selection = ThemeSelection::from_config(&AppConfig::default(), Some(true));
    selection.choose(builtin(ThemeId::OneLight), &[]);
    selection.choose(builtin(ThemeId::MonokaiDark), &[]);
    let mut config = AppConfig::default();
    selection.write_to(&mut config);
    assert_eq!(config.theme, "monokai");
    assert_eq!(
        ThemeSelection::from_config(&config, Some(true)),
        selection.clone()
    );
}

#[test]
fn a_user_theme_belongs_to_the_mode_of_its_active_pane() {
    // Whatever the inactive pane, seen in a split view only.
    let [_, pale @ ..] = PALE;
    let [_, deep @ ..] = DEEP;
    let with_inactive = |inactive, rest: [u32; 5]| {
        let mut colors = [inactive; 6];
        colors[1..].copy_from_slice(&rest);
        colors
    };
    assert!(are_light(with_inactive(DEEP[0], pale)));
    assert!(!are_light(with_inactive(PALE[0], deep)));

    let mut themes = vec![custom("theme-1", ThemeId::Dark, PALE)];
    let mine = ThemeChoice::Custom("theme-1".into());
    let mut selection = ThemeSelection::from_config(&AppConfig::default(), Some(false));
    selection.choose(mine.clone(), &themes);
    assert_eq!(*selection.shown(), mine);

    // Recolored dark, it leaves the light mode to Oxyde's theme.
    themes[0] = custom("theme-1", ThemeId::Dark, DEEP);
    selection.refit(&themes, ThemeId::Dark);
    selection.choose(mine.clone(), &themes);
    assert_eq!(*selection.shown(), builtin(ThemeId::Light));
    selection.set_system_dark(Some(true));
    assert_eq!(*selection.shown(), mine);

    // Deleted, it gives way to the theme it started from.
    selection.refit(&[], ThemeId::OneDark);
    assert_eq!(*selection.shown(), builtin(ThemeId::OneDark));
}

#[test]
fn a_mode_set_by_hand_to_an_unfit_or_missing_theme_falls_back() {
    let config = AppConfig {
        light_theme: "monokai".into(),
        dark_theme: "custom:theme-9".into(),
        ..Default::default()
    };
    let mut selection = ThemeSelection::from_config(&config, Some(false));
    assert_eq!(*selection.shown(), builtin(ThemeId::Light));
    selection.set_system_dark(Some(true));
    assert_eq!(*selection.shown(), builtin(ThemeId::Dark));
}
