use super::*;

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

/// Run alone in a fresh test process: the packs stay loaded between analyses.
#[cfg(target_os = "windows")]
#[test]
#[ignore = "Measures one-time syntax initialization; run alone with --nocapture"]
fn syntax_initialization_memory() {
    let platform = crate::platform::platform();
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
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap();
    let samples = [
        ("Rust", "x.rs", read("vendor/mden-syntax/src/grammars.rs")),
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
        (
            "Markdown",
            "x.md",
            read("docs/architecture/content/previews.md"),
        ),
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
            one_line(&read("docs/architecture/content/previews.md"), "#"),
        ),
        ("Svelte", "x.svelte", SVELTE_SAMPLE.to_owned()),
        ("TypeScript", "x.ts", TYPESCRIPT_SAMPLE.to_owned()),
        ("TSX", "x.tsx", format!("{TYPESCRIPT_SAMPLE}{JSX_SAMPLE}")),
        ("JSX", "x.jsx", JSX_SAMPLE.to_owned()),
    ];
    let platform = crate::platform::platform();
    let run = |path: &str, source: &str| {
        let grammar = mden_syntax::grammar(path, "").unwrap();
        let started = std::time::Instant::now();
        mden_syntax::analyse(grammar, source, None, None, |_| true);
        started.elapsed()
    };
    for (label, path, source) in samples {
        if mden_syntax::grammar(path, "").is_none() {
            println!("{label:<10} no grammar");
            continue;
        }
        let before = platform.process_memory_snapshot().unwrap().private_bytes;
        let first = run(path, &source);
        let after = platform.process_memory_snapshot().unwrap().private_bytes;
        let second = run(path, &source);
        // Compares the colors of both regex engines.
        let mut digest = blake3::Hasher::new();
        for span in highlight(path, &source) {
            digest.update(format!("{:?}:{};", span.range, span.kind as u8).as_bytes());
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
    let mut end = line.len().min(mden_syntax::MAX_LINE_BYTES - 1);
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
        ("fn", Kind::Keyword),
        ("run", Kind::Name),
    ] {
        assert_kind_at("README.md", source, token, kind);
    }
    assert_sorted_and_disjoint(&highlight("README.md", source));
}

#[test]
fn markdown_fences_in_quotes_and_lists_keep_their_language() {
    let source = "> ```sql\r\n> SELECT 'é';\r\n> ```\r\n\r\n- item\r\n\r\n  ```rust\r\n  /* a\r\n  b */ fn run() {}\r\n  ```\r\n\r\n```\r\nfn plain() {}\r\n```\r\n";
    assert_kind_at("notes.md", source, "SELECT", Kind::Keyword);
    assert_kind_at("notes.md", source, "'é'", Kind::String);
    assert_kind_at("notes.md", source, "b */", Kind::Comment);
    assert_kind_at("notes.md", source, "fn run", Kind::Keyword);
    let spans = highlight("notes.md", source);
    assert_sorted_and_disjoint(&spans);
    // A fence without a language stays plain, the opening quote marker Markdown.
    let plain = source.find("fn plain").unwrap();
    assert!(!spans.iter().any(|span| span.range.contains(&plain)));
    assert!(spans
        .iter()
        .any(|span| span.kind == Kind::Heading && span.range.contains(&0)));
}
