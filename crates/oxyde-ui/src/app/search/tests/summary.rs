use super::*;
use crate::app::search::{search_path, QuickSearchState, SearchCancellation};
use oxyde_config::models::preferences::Language;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn advanced(options: AdvancedSearchOptions) -> TabState {
    let path = format!(
        "search://{}",
        serde_json::to_string(&("advanced", "/tmp/data", options)).unwrap()
    );
    TabState::new("tab".into(), path)
}

/// Without the marks Fluent puts around values.
fn plain(text: &str) -> String {
    text.replace(['\u{2068}', '\u{2069}'], "")
}

#[::core::prelude::v1::test]
fn a_content_only_advanced_search_is_titled_with_its_content() {
    let tab = advanced(AdvancedSearchOptions {
        content: "needle".into(),
        ..Default::default()
    });
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let label = search_label(&tab.path, &i18n).unwrap();
        assert!(
            label.contains("needle") && label.contains("data"),
            "{label}"
        );
    }
}

#[::core::prelude::v1::test]
fn a_search_is_named_after_its_text_and_folder() {
    let i18n = I18n::for_language(Language::French);
    let label = |path: &str| plain(&search_label(path, &i18n).unwrap());
    assert_eq!(label(&search_path("/tmp/data", "a")), "« a » dans data");
    // Without a text, only the criteria tell what was searched.
    let sized = advanced(AdvancedSearchOptions {
        min_size: Some(1024),
        ..Default::default()
    });
    assert_eq!(label(&sized.path), "Rechercher dans data");
}

#[::core::prelude::v1::test]
fn the_summary_tells_every_criterion_the_title_leaves_out() {
    let i18n = I18n::for_language(Language::French);
    let format = crate::format::DateFormat::default();
    let tab = advanced(AdvancedSearchOptions {
        query: "*.pdf".into(),
        content: "total".into(),
        archives: true,
        case_sensitive: true,
        max_size: Some(2048),
        min_date: Some(1_760_000_000_000),
        ..Default::default()
    });
    let summary = tab.search_summary(true, &i18n, format);
    assert_eq!(plain(&summary.title), "Rechercher « *.pdf » dans data");
    let details = plain(&summary.details);
    let parts: Vec<&str> = details.split(" • ").collect();
    assert_eq!(parts[0], "Contenu : total");
    assert!(parts[1].starts_with("Taille : ≤ 2"), "{}", parts[1]);
    assert!(parts[2].contains("≥ "), "{}", parts[2]);
    assert_eq!(
        parts[3..],
        [
            "Sans les sous-dossiers",
            "Archives comprises",
            "Respecter la casse"
        ]
    );
    let tooltip = plain(&summary.tooltip);
    let lines: Vec<&str> = tooltip.lines().collect();
    assert_eq!(lines[..2], ["Rechercher « *.pdf » dans data", "/tmp/data"]);
    assert_eq!(lines[2..], parts[..]);
    // A narrow bar keeps the words for its tooltip.
    let narrow = tab.search_summary(false, &i18n, format);
    assert_eq!(plain(&narrow.title), "« *.pdf » dans data");
    assert_eq!(narrow.tooltip, summary.tooltip);

    // The usual criteria go without saying.
    let usual = advanced(AdvancedSearchOptions {
        query: "a".into(),
        recursive: true,
        ..Default::default()
    });
    assert_eq!(usual.search_summary(true, &i18n, format).details, "");
    assert!(usual.is_advanced_search());
    let quick = TabState::new("tab".into(), search_path("/tmp/data", "a"));
    assert!(!quick.is_advanced_search());
    assert_eq!(quick.search_summary(true, &i18n, format).details, "");
}

#[::core::prelude::v1::test]
fn a_search_stopped_or_cut_short_says_so() {
    let i18n = I18n::for_language(Language::French);
    let mut tab = TabState::new("tab".into(), search_path("/tmp/data", "a"));
    let token = Arc::new(AtomicBool::new(false));
    tab.quick_search = Some(QuickSearchState {
        root: "/tmp/data".into(),
        query: "a".into(),
        running: true,
        cancellation: Arc::new(SearchCancellation(token.clone())),
        ..Default::default()
    });
    assert!(tab.search_warning(&i18n).is_none());
    // Typed again, the text cancels the search but another one follows.
    token.store(true, Ordering::Relaxed);
    assert!(tab.search_warning(&i18n).is_none());
    let search = tab.quick_search.as_mut().unwrap();
    search.running = false;
    search.stopped = true;
    search.limited = true;
    let (label, detail) = tab.search_warning(&i18n).unwrap();
    assert_eq!(
        label,
        "Recherche arrêtée • Limite de \u{2068}500\u{202f}000\u{2069} résultats atteinte"
    );
    assert_eq!(
        detail,
        "Recherche arrêtée\nLimite de \u{2068}500\u{202f}000\u{2069} résultats atteinte"
    );
}
