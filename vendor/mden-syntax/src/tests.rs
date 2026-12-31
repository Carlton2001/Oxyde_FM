use crate::{
    Kind, MAX_BYTES, MAX_LINE_BYTES, Span, grammar,
    grammars::{Cache, Entry, Grammar, IDLE_RELEASE, PACKS, Pack, Packs, expire, find, load_packs},
    highlight,
};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use syntect::parsing::SyntaxSet;

fn grammar_name(path: &str) -> Option<String> {
    grammar(path, "").map(|grammar| grammar.name().to_owned())
}

fn assert_kind_at(path: &str, source: &str, token: &str, kind: Kind) {
    let at = source.find(token).unwrap();
    let spans = highlight(path, source);
    assert!(
        spans
            .iter()
            .any(|span| span.kind == kind && span.range.contains(&at)),
        "{path}: missing {kind:?} at {token}"
    );
}

#[test]
fn categories_round_trip_through_their_colour() {
    for kind in Kind::ALL {
        assert_eq!(Kind::from_category(kind as u8), Some(kind));
    }
    assert_eq!(Kind::from_category(0), None);
    assert_eq!(Kind::from_category(11), None);
}

#[test]
fn each_pack_resolves_its_links_and_the_lightest_grammar_wins() {
    for pack in PACKS {
        assert!(pack.load().find_unlinked_contexts().is_empty(), "{pack:?}");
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
        ("app.ts", "TypeScript"),
        ("lib.MTS", "TypeScript"),
        ("View.tsx", "TypeScriptReact"),
        ("View.jsx", "JavaScript (Babel)"),
        // Visual Studio projects are read as XML.
        ("App.csproj", "XML"),
        ("App.vcxproj", "XML"),
        ("view.XAML", "XML"),
    ] {
        assert_eq!(grammar_name(path).as_deref(), Some(name), "{path}");
    }
    let packs = load_packs();
    assert_eq!(find(&packs, "main.rs", "").unwrap().0, Pack::Syntect);
    assert_eq!(find(&packs, "Cargo.toml", "").unwrap().0, Pack::Bat);
}

#[test]
fn code_block_languages_resolve_through_names_and_aliases() {
    for (language, name) in [
        ("rust", "Rust"),
        ("rs", "Rust"),
        ("python", "Python"),
        ("javascript", "JavaScript"),
        ("jsx", "JavaScript (Babel)"),
        ("TS", "TypeScript"),
        ("mts", "TypeScript"),
        ("cts", "TypeScript"),
        ("typescript", "TypeScript"),
        ("TSX", "TypeScriptReact"),
        ("TypeScriptReact", "TypeScriptReact"),
        ("bash", "Bourne Again Shell (bash)"),
        ("shell", "Bourne Again Shell (bash)"),
        ("json", "JSON"),
        ("jsonc", "JSON"),
        ("toml", "TOML"),
        ("yaml", "YAML"),
        ("c", "C"),
        ("cpp", "C++"),
        ("c++", "C++"),
        ("cs", "C#"),
        ("c#", "C#"),
        ("csharp", "C#"),
        ("sql", "SQL"),
        ("html", "HTML"),
        ("css", "CSS"),
        ("sass", "Sass"),
        ("fish", "Fish"),
        ("ps1", "PowerShell"),
        ("powershell", "PowerShell"),
        ("pwsh", "PowerShell"),
        ("go", "Go"),
        ("golang", "Go"),
        ("java", "Java"),
        ("lua", "Lua"),
        ("ruby", "Ruby"),
        ("docker", "Dockerfile"),
        ("objc", "Objective-C"),
        ("batch", "Batch File"),
        ("xaml", "XML"),
    ] {
        assert_eq!(
            grammar_name(&format!("block.{language}")).as_deref(),
            Some(name),
            "{language}"
        );
    }
    // Plain text colors nothing, so no grammar is kept for it.
    assert!(grammar_name("notes.txt").is_none());
    assert!(grammar_name("block.txt").is_none());
    assert!(grammar_name("block.mden-unknown").is_none());
}

fn entry(grammar: &Arc<Grammar>, used: Instant) -> Entry {
    Entry {
        pack: Pack::Syntect,
        grammar: grammar.clone(),
        used,
    }
}

#[test]
fn idle_grammars_are_released_one_by_one() {
    let start = Instant::now();
    let search = Arc::new(SyntaxSet::new());
    let packs: Packs = [search.clone(), Arc::new(SyntaxSet::new())];
    let own = |index| {
        Arc::new(Grammar {
            set: Arc::new(SyntaxSet::new()),
            index,
        })
    };
    let (first, second) = (own(0), own(1));
    let mut cache = Cache {
        packs: Some((packs, start + Duration::from_secs(8))),
        grammars: vec![
            entry(&first, start),
            entry(&second, start + Duration::from_secs(8)),
        ],
    };
    drop((first, second));
    let (released, next) = expire(&mut cache, start + IDLE_RELEASE);
    assert_eq!(
        (released.grammars.len(), released.packs.is_some()),
        (1, false)
    );
    assert_eq!(cache.grammars[0].grammar.index, 1);
    assert_eq!(next, Some(Duration::from_secs(8)));
    // A grammar an analysis still holds stays, however long unused; the idle
    // search packs go.
    let held = cache.grammars[0].grammar.clone();
    let late = start + IDLE_RELEASE + Duration::from_secs(8);
    let (released, _) = expire(&mut cache, late);
    assert_eq!(
        (released.grammars.len(), released.packs.is_some()),
        (0, true)
    );
    drop(held);
    let (released, next) = expire(&mut cache, late);
    assert_eq!(released.grammars.len(), 1);
    assert_eq!(next, None);

    // A released grammar that compiled in a search pack takes the packs along.
    let shared = Arc::new(Grammar {
        set: search.clone(),
        index: 0,
    });
    let mut cache = Cache {
        packs: Some(([search, Arc::new(SyntaxSet::new())], late)),
        grammars: vec![entry(&shared, start)],
    };
    drop(shared);
    let (released, next) = expire(&mut cache, late);
    assert_eq!(
        (released.grammars.len(), released.packs.is_some()),
        (1, true)
    );
    assert_eq!(next, None);
}

#[test]
fn rust_multiline_comments_preserve_context_and_utf8_boundaries() {
    let text = "/* début\nfin */\nlet valeur = \"été\";\n";
    let spans = highlight("example.rs", text);
    let second_line = text.find("fin").unwrap();
    assert!(
        spans
            .iter()
            .any(|span| span.kind == Kind::Comment && span.range.contains(&second_line))
    );
    let string = text.find("été").unwrap();
    assert!(
        spans
            .iter()
            .any(|span| span.kind == Kind::String && span.range.contains(&string))
    );
    for span in &spans {
        assert!(text.is_char_boundary(span.range.start));
        assert!(text.is_char_boundary(span.range.end));
    }
    assert!(
        spans
            .windows(2)
            .all(|pair| pair[0].range.end <= pair[1].range.start)
    );
}

#[test]
fn windows_line_endings_keep_the_colours() {
    for (path, text) in [
        ("x.md", "Title\n===\n\nText *x*\n"),
        ("x.sh", "cat <<EOF\nx\nEOF\nif [ 1 ]; then echo a; fi\n"),
        ("x.c", "#define A \\\n 1\nint y;\n"),
    ] {
        let windows = text.replace('\n', "\r\n");
        // Positions without the `\r` that precede them.
        let place = |byte: usize| byte - windows[..byte].matches('\r').count();
        let mut spans = highlight(path, &windows);
        assert!(
            spans
                .iter()
                .all(|span| !windows[..span.range.end].ends_with('\r'))
        );
        for span in &mut spans {
            span.range = place(span.range.start)..place(span.range.end);
        }
        assert_eq!(spans, highlight(path, text), "{path}");
    }
}

#[test]
fn unknown_and_oversized_texts_stay_plain() {
    assert!(highlight("file.mdenunknown", "ordinary words").is_empty());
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
    assert!(!xml.is_empty());
    assert_eq!(highlight("view.XAML", source), xml);
}

#[test]
fn typescript_colors_type_annotations() {
    let source = "// comment\ninterface User { name: string }\nconst name: string = \"World\";\nif (name) { return 1; }\n";
    for path in ["app.ts", "View.tsx"] {
        for (token, kind) in [
            ("comment", Kind::Comment),
            ("interface", Kind::Keyword),
            ("string", Kind::Name),
            ("World", Kind::String),
            ("if", Kind::Keyword),
            ("1", Kind::Constant),
        ] {
            assert_kind_at(path, source, token, kind);
        }
    }
}

#[test]
fn bat_grammars_color_the_languages_syntect_lacks() {
    let toml = "[package]\nname = \"oxyde\" # comment\n";
    assert_kind_at("Cargo.toml", toml, "oxyde", Kind::String);
    assert_kind_at("Cargo.toml", toml, "comment", Kind::Comment);
    assert_kind_at(
        "Dockerfile",
        "FROM rust:1\nRUN cargo build\n",
        "FROM",
        Kind::Keyword,
    );
}

#[test]
fn powershell_comments_variables_keywords_and_interpolated_strings_are_colored() {
    let source = "# comment\n$name = \"World\"\nif ($true) { Write-Host \"Hello $name\" }\n";
    for extension in ["ps1", "psm1", "psd1"] {
        let path = format!("example.{extension}");
        for (token, kind) in [
            ("comment", Kind::Comment),
            ("$name", Kind::Variable),
            ("if", Kind::Keyword),
            ("World", Kind::String),
        ] {
            assert_kind_at(&path, source, token, kind);
        }
    }
}

#[test]
fn powershell_unicode_escapes_keep_their_semantics() {
    for escape in ["`u{41}", "`u{1F600}", "`u{10FFFF}", "`u{0FFFF}"] {
        let source = format!("Write-Host \"{escape}\"\n");
        assert_kind_at("escape.ps1", &source, escape, Kind::Constant);
    }
}

#[test]
fn scss_variables_mixins_and_nested_rules_use_the_sass_contexts() {
    let source = "// comment\n$color: #ff0000;\n@mixin theme($tone) {\n  .nested { color: $tone; content: \"hello\"; }\n}\n";
    for (token, kind) in [
        ("comment", Kind::Comment),
        ("$color", Kind::Variable),
        ("@mixin", Kind::Keyword),
        ("hello", Kind::String),
    ] {
        assert_kind_at("example.scss", source, token, kind);
    }
}

#[test]
fn markdown_source_uses_its_own_categories() {
    let source = "# Titre\n\n- Été **fort** et *italique* [lien](url) `code` <br>\n";
    for (token, kind) in [
        ("#", Kind::Heading),
        ("Titre", Kind::Heading),
        ("-", Kind::Heading),
        ("**", Kind::Comment),
        ("fort", Kind::Bold),
        ("italique", Kind::Italic),
        ("lien", Kind::Keyword),
        ("url", Kind::Keyword),
        ("code", Kind::String),
        ("br", Kind::Keyword),
    ] {
        assert_kind_at("README.md", source, token, kind);
    }
}

/// Drops the outer spans over `code` and colours it as one keyword.
struct Block {
    code: std::ops::Range<usize>,
    taken: bool,
}

impl crate::Embeds for Block {
    fn outside(&mut self, range: &std::ops::Range<usize>) -> bool {
        range.end <= self.code.start || range.start >= self.code.end
    }

    fn take_before(&mut self, _: &str, end: usize, spans: &mut Vec<Span>) {
        if !self.taken && self.code.start < end {
            self.taken = true;
            spans.push(Span {
                range: self.code.clone(),
                kind: Kind::Keyword,
            });
        }
    }
}

#[test]
fn embedded_code_replaces_the_outer_spans_in_order() {
    let source = "# One\n\n```\nwhatever\n```\n\n# Two\n";
    let start = source.find("whatever").unwrap();
    let mut block = Block {
        code: start..start + "whatever\n".len(),
        taken: false,
    };
    let mut spans = Vec::new();
    crate::analyse(
        grammar("x.md", "").unwrap(),
        source,
        None,
        Some(&mut block),
        |chunk| {
            spans.extend(chunk);
            true
        },
    );
    let inside: Vec<_> = spans
        .iter()
        .filter(|span| span.range.start < block.code.end && span.range.end > block.code.start)
        .collect();
    assert_eq!(
        inside,
        [&Span {
            range: block.code.clone(),
            kind: Kind::Keyword
        }]
    );
    assert!(
        spans
            .windows(2)
            .all(|pair| pair[0].range.end <= pair[1].range.start)
    );
    assert!(spans.last().unwrap().range.start > block.code.end);
}

/// The notices of the two-face grammars, which ship with both applications.
fn notices() -> String {
    let mut notices = format!(
        "# two-face grammar notices\n\n\
         The grammars bat curates are embedded through `two-face` {}. These are the \
         licenses two-face records for them.\n\n",
        two_face::acknowledgement::url()
            .rsplit_once("/tag/")
            .and_then(|(_, rest)| rest.split_once('/'))
            .map_or("", |(tag, _)| tag)
    );
    for license in two_face::acknowledgement::listing().for_syntaxes() {
        license.write_md(&mut notices);
    }
    notices
}

/// With `MDEN_SYNTAX_WRITE_NOTICES` set, writes them instead.
#[test]
fn two_face_notices_are_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("notices/two-face-NOTICES.md");
    if std::env::var_os("MDEN_SYNTAX_WRITE_NOTICES").is_some() {
        std::fs::write(&path, notices()).unwrap();
    }
    // A Windows checkout may turn the line breaks into CRLF.
    let written = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    assert!(
        written == notices(),
        "two-face changed: run MDEN_SYNTAX_WRITE_NOTICES=1 cargo test -p mden-syntax notices"
    );
}
