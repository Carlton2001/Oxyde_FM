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

fn grammar_name(path: &str, text: &str) -> Option<String> {
    grammar(path, text).map(|grammar| grammar.syntax().name.clone())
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
        ("block.typescript", "TypeScript"),
        ("View.tsx", "TypeScriptReact"),
        ("View.jsx", "JavaScript (Babel)"),
        // Visual Studio projects are read as XML.
        ("App.csproj", "XML"),
        ("App.vcxproj", "XML"),
    ] {
        assert_eq!(grammar_name(path, "").as_deref(), Some(name), "{path}");
    }
    let packs = load_packs();
    assert_eq!(find(&packs, "main.rs", "").unwrap().0, Pack::Syntect);
    assert_eq!(find(&packs, "Cargo.toml", "").unwrap().0, Pack::Bat);
}

#[test]
fn code_block_languages_resolve_through_names_and_aliases() {
    for (language, name) in [
        ("rust", "Rust"),
        ("javascript", "JavaScript"),
        ("jsx", "JavaScript (Babel)"),
        ("c++", "C++"),
        ("c#", "C#"),
        ("csharp", "C#"),
        ("powershell", "PowerShell"),
        ("pwsh", "PowerShell"),
        ("shell", "Bourne Again Shell (bash)"),
        ("golang", "Go"),
        ("docker", "Dockerfile"),
        ("objc", "Objective-C"),
        ("jsonc", "JSON"),
        ("batch", "Batch File"),
    ] {
        assert_eq!(
            grammar_name(&format!("block.{language}"), "").as_deref(),
            Some(name),
            "{language}"
        );
    }
    // Plain text colors nothing, so no grammar is kept for it.
    assert!(grammar_name("notes.txt", "").is_none());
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
fn typescript_colors_type_annotations() {
    let source = "// comment\ninterface User { name: string }\nconst name: string = \"World\";\nif (name) { return 1; }\n";
    for path in ["app.ts", "View.tsx"] {
        for (token, kind) in [
            ("comment", 1),
            ("interface", 4),
            ("string", 5),
            ("World", 2),
            ("if", 4),
            ("1", 3),
        ] {
            assert_kind_at(path, source, token, kind);
        }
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
        "two-face changed: run scripts/syntax-notices"
    );
    for license in two_face::acknowledgement::listing().for_syntaxes() {
        let mut section = String::new();
        license.write_md(&mut section);
        assert!(notices.contains(&section), "{}", license.rel_path.display());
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
fn powershell_unicode_escapes_keep_their_semantics() {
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

/// Run alone in a fresh test process: each grammar compiles its regexes on first
/// use, and grammars embedding others are measured after the ones they embed.
#[cfg(target_os = "windows")]
#[test]
#[ignore = "Measures each grammar's first and second analysis; run alone with --nocapture"]
fn syntax_grammar_costs() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap();
    let samples = [
        ("Rust", "x.rs", read("src/ui/app/viewer/text/syntax.rs")),
        (
            "Python",
            "x.py",
            read("scripts/linux-third-party-notices.py"),
        ),
        (
            "JavaScript",
            "x.js",
            read("scripts/generate-viewer-cursors.cjs"),
        ),
        ("Bash", "x.sh", read("packaging/linux/install.sh")),
        ("PowerShell", "x.ps1", read("scripts/test-windows.ps1")),
        ("TOML", "x.toml", read("Cargo.toml")),
        ("C++", "x.cpp", CPP_SAMPLE.to_owned()),
        ("HTML", "x.html", HTML_SAMPLE.to_owned()),
        ("Markdown", "x.md", read("docs/architecture/previews.md")),
        ("README.md", "x.md", read("README.md")),
        // Single lines just under MAX_LINE_BYTES, as in minified files.
        (
            "JS line",
            "x.js",
            one_line(&read("scripts/generate-viewer-cursors.cjs"), "//"),
        ),
        (
            "MD line",
            "x.md",
            one_line(&read("docs/architecture/previews.md"), "#"),
        ),
        ("Svelte", "x.svelte", SVELTE_SAMPLE.to_owned()),
        ("TypeScript", "x.ts", TYPESCRIPT_SAMPLE.to_owned()),
        ("TSX", "x.tsx", format!("{TYPESCRIPT_SAMPLE}{JSX_SAMPLE}")),
        ("JSX", "x.jsx", JSX_SAMPLE.to_owned()),
    ];
    let platform = oxyde_lib::platform::platform();
    let theme = Theme::default();
    let run = |set: &SyntaxSet, syntax: &SyntaxReference, source: &str| {
        let started = Instant::now();
        let mut highlighter = HighlightLines::new(syntax, &theme);
        for line in syntect::util::LinesWithEndings::from(source) {
            highlighter.highlight_line(line, set).unwrap();
        }
        started.elapsed()
    };
    for (label, path, source) in samples {
        let Some(grammar) = grammar(path, "") else {
            println!("{label:<10} no grammar");
            continue;
        };
        let (set, syntax) = (&grammar.set, grammar.syntax());
        let before = platform.process_memory_snapshot().unwrap().private_bytes;
        let first = run(set, syntax, &source);
        let after = platform.process_memory_snapshot().unwrap().private_bytes;
        let second = run(set, syntax, &source);
        // Compares the colors of both regex engines.
        let mut digest = blake3::Hasher::new();
        for span in highlight(path, &source) {
            digest.update(format!("{:?}:{};", span.range, span.kind).as_bytes());
        }
        println!(
            "{label:<10} {:>6} lines  first={:>8.1} ms  second={:>7.1} ms  private_delta={:>6.1} MiB  colors={}",
            source.lines().count(),
            first.as_secs_f64() * 1000.0,
            second.as_secs_f64() * 1000.0,
            (after as f64 - before as f64) / (1024.0 * 1024.0),
            &digest.finalize().to_hex()[..12],
        );
    }
}

#[cfg(target_os = "windows")]
fn one_line(source: &str, comment: &str) -> String {
    let line = source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(comment) && !line.starts_with('*'))
        .collect::<Vec<_>>()
        .join(" ");
    let mut end = line.len().min(MAX_LINE_BYTES - 1);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n", &line[..end])
}

#[cfg(target_os = "windows")]
const CPP_SAMPLE: &str = r#"#include <vector>
#include <string>
#define SQUARE(x) ((x) * (x))
namespace demo {
/* Block comment */
template <typename T>
class Stack : public Base {
public:
    explicit Stack(std::size_t capacity) : items_(), capacity_(capacity) {}
    virtual ~Stack() override = default;
    void push(const T& value) noexcept { items_.push_back(value); }
    [[nodiscard]] auto size() const -> std::size_t { return items_.size(); }
private:
    std::vector<T> items_;
    std::size_t capacity_ = 0x10u;
};
enum class Color : unsigned char { Red = 1, Green = 2 };
static constexpr double ratio = 1.5e-3;
int main(int argc, char** argv) {
    auto lambda = [&](int value) mutable { return SQUARE(value) + 'a'; };
    for (int i = 0; i < argc; ++i) { std::string s = R"(raw)" "text\n"; }
    switch (argc) { case 1: break; default: return lambda(2); }
    return 0;
}
} // namespace demo
"#;

#[cfg(target_os = "windows")]
const HTML_SAMPLE: &str = r#"<!DOCTYPE html>
<html lang="fr">
<head>
  <meta charset="utf-8">
  <title>Démo</title>
  <style>
    body { font: 14px/1.5 sans-serif; color: #333; }
    .card:hover > a[href^="http"] { margin: 0 auto !important; }
    @media (max-width: 600px) { .card { display: none; } }
  </style>
  <script>
    const items = [1, 2, 3].map((n) => n * 2);
    function greet(name) { return `Hello ${name}`; }
    document.addEventListener("DOMContentLoaded", () => console.log(greet("x")));
  </script>
</head>
<body>
  <!-- comment -->
  <main class="card" id="main" data-value='42'>
    <a href="https://example.com">Lien &amp; texte</a>
    <input type="text" disabled>
  </main>
</body>
</html>
"#;

#[cfg(target_os = "windows")]
const SVELTE_SAMPLE: &str = r#"<script>
  import { onMount } from "svelte";
  export let name = "world";
  let count = 0;
  $: doubled = count * 2;
  onMount(() => { count = 1; });
</script>

<h1 class:active={count > 0}>Hello {name}!</h1>
{#if count > 1}
  <p>{doubled}</p>
{:else}
  <button on:click={() => count++}>Click</button>
{/if}
{#each [1, 2] as item (item)}<span>{item}</span>{/each}

<style>
  h1 { color: #ff3e00; font-weight: 100; }
</style>
"#;

#[cfg(target_os = "windows")]
const JSX_SAMPLE: &str = r#"export function List({ items, onPick }) {
  const [open, setOpen] = useState(false);
  return (
    <ul className="list" hidden={!open}>
      {items.map((item) => <li key={item.id} onClick={() => onPick(item)}>{item.name}</li>)}
      <Button variant="primary" onClick={() => setOpen(!open)}>Toggle</Button>
    </ul>
  );
}
"#;

#[cfg(target_os = "windows")]
const TYPESCRIPT_SAMPLE: &str = r#"import { readFile } from "node:fs/promises";
// comment
export interface User<T extends object = {}> {
  readonly id: number;
  name?: string;
  meta: Record<string, T>;
}
type Handler = (event: CustomEvent<{ id: number }>) => Promise<void>;
enum Kind { A = "a", B = "b" }
export abstract class Store<T> implements Iterable<T> {
  private items: T[] = [];
  constructor(protected readonly limit: number) {}
  abstract key(item: T): string;
  *[Symbol.iterator](): Iterator<T> { yield* this.items; }
  async load(path: string): Promise<T[]> {
    const text = await readFile(path, "utf8");
    return JSON.parse(text) as T[];
  }
}
const pick = <K extends keyof User>(user: User, key: K): User[K] => user[key];
let value: unknown = /ab+c/gi.test(`x${1 + 2}`) ? null : undefined;
"#;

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
