use super::*;

#[test]
fn rust_multiline_comments_preserve_context_and_utf8_boundaries() {
    let text = "/* début\nfin */\nlet valeur = \"été\";\n";
    let spans = highlight("example.rs", text);
    let second_line = text.find("fin").unwrap();
    assert!(spans
        .iter()
        .any(|span| span.kind == 1 && span.range.contains(&second_line)));
    let string = text.find("été").unwrap();
    assert!(spans
        .iter()
        .any(|span| span.kind == 2 && span.range.contains(&string)));
    for span in &spans {
        assert!(text.is_char_boundary(span.range.start));
        assert!(text.is_char_boundary(span.range.end));
    }
    assert!(spans
        .windows(2)
        .all(|pair| pair[0].range.end <= pair[1].range.start));
}

#[test]
fn unknown_and_oversized_files_keep_plain_text() {
    assert!(highlight("file.oxydeunknown", "ordinary words").is_empty());
    assert!(highlight("file.rs", &"x".repeat(MAX_BYTES + 1)).is_empty());
    assert!(highlight("file.rs", &"x".repeat(MAX_LINE_BYTES + 1)).is_empty());
}

#[test]
fn plain_text_is_not_guessed_from_code_but_unknown_files_can_use_a_shebang() {
    let rust = "fn main() { let x = \"hello\"; }\n";
    assert!(highlight("example.txt", rust).is_empty());
    assert!(highlight("example.unknown", rust).is_empty());
    assert!(!highlight("example.rs", rust).is_empty());
    assert!(!highlight("script", "#!/usr/bin/env python\nprint(\"hello\")\n").is_empty());
}

#[test]
fn xaml_uses_xml_syntax_for_tags_attributes_and_quoted_values() {
    let source = "<Window xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\">\n<TextBlock Text=\"Hello\" />\n</Window>\n";
    let xml = highlight("view.xml", source);
    let xaml = highlight("view.XAML", source);
    assert!(!xaml.is_empty());
    assert_eq!(
        xaml.iter()
            .map(|span| (&span.range, span.kind))
            .collect::<Vec<_>>(),
        xml.iter()
            .map(|span| (&span.range, span.kind))
            .collect::<Vec<_>>()
    );
}

fn grammar(path: &str, text: &str) -> Option<String> {
    syntaxes()
        .for_file(path, text)
        .map(|(_, syntax)| syntax.name.clone())
}

#[test]
fn each_pack_resolves_its_links_and_the_lightest_grammar_wins() {
    let syntaxes = syntaxes();
    for set in [&syntaxes.syntect, &syntaxes.extra, &syntaxes.bat] {
        assert!(set.find_unlinked_contexts().is_empty());
    }
    for (path, name) in [
        ("profile.ps1", "PowerShell"),
        ("module.PSM1", "PowerShell"),
        ("manifest.psd1", "PowerShell"),
        ("style.scss", "SCSS"),
        ("style.sass", "Sass"),
        ("config.fish", "Fish"),
        ("macros.inc", "HTML"),
        ("Cargo.toml", "TOML"),
        ("Cargo.lock", "TOML"),
        ("settings.ini", "INI"),
        ("Dockerfile", "Dockerfile"),
        ("main.kt", "Kotlin"),
        // Syntect's grammars stay first where both packs have one.
        ("main.rs", "Rust"),
        ("page.html", "HTML"),
        ("script.py", "Python"),
        ("app.js", "JavaScript"),
        // TypeScript is read as JavaScript, Visual Studio projects as XML.
        ("app.ts", "JavaScript"),
        ("View.tsx", "JavaScript"),
        ("View.jsx", "JavaScript"),
        ("lib.MTS", "JavaScript"),
        ("block.typescript", "JavaScript"),
        ("App.csproj", "XML"),
        ("App.vcxproj", "XML"),
    ] {
        assert_eq!(grammar(path, "").as_deref(), Some(name), "{path}");
    }
    assert!(std::ptr::eq(
        syntaxes.for_file("main.rs", "").unwrap().0,
        &syntaxes.syntect
    ));
}

#[test]
fn typescript_grammars_are_never_chosen() {
    for name in EXCLUDED {
        let typescript = syntaxes();
        let syntax = typescript.bat.find_syntax_by_name(name).unwrap();
        let first_line = syntax.first_line_match.clone().unwrap_or_default();
        for path in syntax
            .file_extensions
            .iter()
            .map(|ext| format!("file.{ext}"))
        {
            assert_ne!(
                grammar(&path, &first_line).as_deref(),
                Some(*name),
                "{path}"
            );
        }
    }
}

#[test]
fn typescript_keeps_comments_strings_and_shared_keywords() {
    let source = "// comment\nconst name: string = \"World\";\nif (name) { return 1; }\n";
    for (token, kind) in [("comment", 1), ("World", 2), ("if", 4), ("1", 3)] {
        assert_kind_at("app.ts", source, token, kind);
    }
}

#[test]
fn bat_grammars_color_the_languages_syntect_lacks() {
    assert_kind_at(
        "Cargo.toml",
        "[package]\nname = \"oxyde\" # comment\n",
        "oxyde",
        2,
    );
    assert_kind_at(
        "Cargo.toml",
        "[package]\nname = \"oxyde\" # comment\n",
        "comment",
        1,
    );
    assert_kind_at("Dockerfile", "FROM rust:1\nRUN cargo build\n", "FROM", 4);
}

#[test]
fn two_face_notices_ship_for_its_release() {
    let notices = include_str!("../../../../../vendor/syntaxes/two-face-NOTICES.md");
    assert!(
        notices.contains(
            two_face::acknowledgement::url()
                .rsplit_once("/tag/")
                .and_then(|(_, rest)| rest.split_once('/'))
                .unwrap()
                .0
        ),
        "two-face changed: run scripts/syntax-dump"
    );
    for license in two_face::acknowledgement::listing().for_syntaxes() {
        let mut section = String::new();
        license.write_md(&mut section);
        assert!(notices.contains(&section), "{}", license.rel_path.display());
    }
}

#[test]
fn embedded_syntaxes_were_compiled_from_the_vendored_grammars() {
    let extra: ExtraSyntaxes = syntect::dumps::from_reader(EXTRA_SYNTAXES).unwrap();
    let sources = [(
        "PowerShell",
        &include_bytes!("../../../../../vendor/syntaxes/PowerShell.sublime-syntax")[..],
    )];
    assert_eq!(extra.len(), sources.len());
    for ((name, hash, syntax), (expected, source)) in extra.iter().zip(sources) {
        assert_eq!((name.as_str(), syntax.name.as_str()), (expected, expected));
        assert_eq!(
            *hash,
            blake3::hash(source).to_hex().to_string(),
            "{name} changed: run scripts/syntax-dump"
        );
    }
}

fn assert_kind_at(path: &str, source: &str, token: &str, kind: u8) {
    let at = source.find(token).unwrap();
    let spans = highlight(path, source);
    assert!(
        spans
            .iter()
            .any(|span| span.kind == kind && span.range.contains(&at)),
        "{path}: missing kind {kind} at {token}"
    );
}

#[test]
fn powershell_comments_variables_keywords_and_interpolated_strings_are_colored() {
    let source = "# comment\n$name = \"World\"\nif ($true) { Write-Host \"Hello $name\" }\n";
    for extension in ["ps1", "psm1", "psd1"] {
        let path = format!("example.{extension}");
        for (token, kind) in [("comment", 1), ("$name", 7), ("if", 4), ("World", 2)] {
            assert_kind_at(&path, source, token, kind);
        }
    }
}

#[test]
fn scss_variables_mixins_and_nested_rules_use_the_sass_contexts() {
    let source = "// comment\n$color: #ff0000;\n@mixin theme($tone) {\n  .nested { color: $tone; content: \"hello\"; }\n}\n";
    for (token, kind) in [("comment", 1), ("$color", 7), ("@mixin", 4), ("hello", 2)] {
        assert_kind_at("example.scss", source, token, kind);
    }
}

#[test]
fn powershell_unicode_escapes_keep_their_semantics_with_the_rust_regex_backend() {
    for escape in ["`u{41}", "`u{1F600}", "`u{10FFFF}", "`u{0FFFF}"] {
        let source = format!("Write-Host \"{escape}\"\n");
        assert_kind_at("escape.ps1", &source, escape, 3);
    }
}

/// Run alone in a fresh test process: the packs stay loaded between analyses.
#[cfg(target_os = "windows")]
#[test]
#[ignore = "Measures one-time syntax initialization; run alone with --nocapture"]
fn syntax_initialization_memory() {
    let platform = oxyde_lib::platform::platform();
    let before = platform.process_memory_snapshot().unwrap();
    super::warm();
    let after = platform.process_memory_snapshot().unwrap();
    println!(
        "syntax initialization: before={before:?}; after={after:?}; private_delta_bytes={}",
        after.private_bytes as i128 - before.private_bytes as i128
    );
}

fn assert_sorted_and_disjoint(spans: &[Span]) {
    for pair in spans.windows(2) {
        assert!(
            pair[0].range.end <= pair[1].range.start,
            "{:?} then {:?}",
            pair[0].range,
            pair[1].range
        );
    }
}

#[test]
fn markdown_source_uses_its_own_categories_and_fence_languages() {
    let source = "# Titre\n\n- Été **fort** et *italique* [lien](url) `code` <br>\n\n```rust\nfn run() {}\n```\n";
    for (token, kind) in [
        ("#", 8),
        ("Titre", 8),
        ("-", 8),
        ("**", 1),
        ("fort", 9),
        ("italique", 10),
        ("lien", 4),
        ("url", 4),
        ("code", 2),
        ("br", 4),
        ("fn", 4),
        ("run", 5),
    ] {
        assert_kind_at("README.md", source, token, kind);
    }
    assert_sorted_and_disjoint(&highlight("README.md", source));
}

#[test]
fn markdown_fences_in_quotes_and_lists_keep_their_language() {
    let source = "> ```sql\r\n> SELECT 'é';\r\n> ```\r\n\r\n- item\r\n\r\n  ```rust\r\n  /* a\r\n  b */ fn run() {}\r\n  ```\r\n\r\n```\r\nfn plain() {}\r\n```\r\n";
    assert_kind_at("notes.md", source, "SELECT", 4);
    assert_kind_at("notes.md", source, "'é'", 2);
    assert_kind_at("notes.md", source, "b */", 1);
    assert_kind_at("notes.md", source, "fn run", 4);
    let spans = highlight("notes.md", source);
    assert_sorted_and_disjoint(&spans);
    // A fence without a language stays plain, the opening quote marker Markdown.
    let plain = source.find("fn plain").unwrap();
    assert!(!spans.iter().any(|span| span.range.contains(&plain)));
    assert!(spans
        .iter()
        .any(|span| span.kind == 8 && span.range.contains(&0)));
}
