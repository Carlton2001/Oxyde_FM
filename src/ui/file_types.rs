//! Shared code-file recognition for grouping, icons and text previews.
//! Includes Oxyde's existing formats and the Syntect 5.3 default syntax inventory.
//! Keep this static: loading syntax grammars must never happen during UI listing.
use std::{collections::HashSet, sync::LazyLock};

const CODE_NAMES: &[&str] = &[
    ".bash_aliases",
    ".bash_completions",
    ".bash_functions",
    ".bash_login",
    ".bash_logout",
    ".bash_profile",
    ".bash_variables",
    ".bashrc",
    ".profile",
    ".textmate_init",
    "adp",
    "appfile",
    "applescript",
    "appraisals",
    "as",
    "asa",
    "asm",
    "asp",
    "bash",
    "bat",
    "berksfile",
    "bib",
    "brewfile",
    "bsh",
    "build",
    "builder",
    "c",
    "c++",
    "capfile",
    "cargo.lock",
    "cc",
    "cfg",
    "cgi",
    "cheffile",
    "cl",
    "clisp",
    "clj",
    "cljs",
    "cls",
    "cmake",
    "cmd",
    "conf",
    "config",
    "config.ru",
    "cp",
    "cpp",
    "cpy",
    "cs",
    "csproj",
    "css",
    "css.erb",
    "css.liquid",
    "csx",
    "cxx",
    "d",
    "dart",
    "ddl",
    "deliverfile",
    "di",
    "diff",
    "dml",
    "dockerfile",
    "dot",
    "dpr",
    "dtml",
    "el",
    "elm",
    "emakefile",
    "env",
    "erb",
    "erbsql",
    "erl",
    "ex",
    "exs",
    "f",
    "f90",
    "fastfile",
    "fcgi",
    "fish",
    "gemfile",
    "gemspec",
    "gnumakefile",
    "go",
    "gql",
    "gradle",
    "graphql",
    "groovy",
    "guardfile",
    "gv",
    "gvy",
    "gyp",
    "gypi",
    "h",
    "h++",
    "haml",
    "hh",
    "hpp",
    "hrl",
    "hs",
    "htc",
    "htm",
    "html",
    "html.erb",
    "hxx",
    "inc",
    "ini",
    "inl",
    "ipp",
    "irbrc",
    "java",
    "jbuilder",
    "jl",
    "js",
    "js.erb",
    "json",
    "jsp",
    "jsx",
    "kt",
    "l",
    "less",
    "lhs",
    "lisp",
    "lsp",
    "ltx",
    "lua",
    "m",
    "mak",
    "make",
    "makefile",
    "markdn",
    "markdown",
    "matlab",
    "md",
    "mdown",
    "mk",
    "ml",
    "mli",
    "mll",
    "mly",
    "mm",
    "mud",
    "ocamlmakefile",
    "opml",
    "p",
    "pas",
    "patch",
    "php",
    "php3",
    "php4",
    "php5",
    "php7",
    "phps",
    "phpt",
    "phtml",
    "pl",
    "pm",
    "pod",
    "podspec",
    "prawn",
    "properties",
    "proto",
    "ps1",
    "psm1",
    "psd1",
    "pxd",
    "pxd.in",
    "pxi",
    "pxi.in",
    "py",
    "py3",
    "pyi",
    "pyw",
    "pyx",
    "pyx.in",
    "r",
    "rabl",
    "rails",
    "rake",
    "rakefile",
    "rantfile",
    "rb",
    "rbx",
    "rd",
    "re",
    "rest",
    "rhtml",
    "rjs",
    "rprofile",
    "rpy",
    "rs",
    "rss",
    "rst",
    "ruby.rail",
    "rxml",
    "s",
    "sass",
    "sbt",
    "scala",
    "scanfile",
    "scm",
    "sconscript",
    "sconstruct",
    "script editor",
    "scss",
    "sh",
    "shtml",
    "simplecov",
    "sln",
    "snakefile",
    "snapfile",
    "sql",
    "sql.erb",
    "ss",
    "sty",
    "sublime-build",
    "sublime-color-scheme",
    "sublime-commands",
    "sublime-completions",
    "sublime-keymap",
    "sublime-macro",
    "sublime-menu",
    "sublime-mousemap",
    "sublime-project",
    "sublime-settings",
    "sublime-syntax",
    "sublime-theme",
    "svelte",
    "svg",
    "swift",
    "t",
    "tcl",
    "tex",
    "textile",
    "thor",
    "thorfile",
    "tld",
    "tmpl",
    "toml",
    "tpl",
    "ts",
    "tsx",
    "vagrantfile",
    "vbs",
    "vcxproj",
    "vue",
    "wscript",
    "xaml",
    "xhtml",
    "xml",
    "xsd",
    "xslt",
    "yaml",
    "yaws",
    "yml",
    "zsh",
];
static CODE_SUFFIXES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| CODE_NAMES.iter().copied().collect());

/// Compiled formats that a syntax lists, which are no text to show.
const BINARY_CODE: &[&str] = &["fasl", "wasm"];
/// Words that name code as an extension (`app.config`), not as a whole file name.
const EXTENSION_ONLY: &[&str] = &["build", "builder", "config"];

pub(crate) fn is_code_file(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if std::path::Path::new(&name)
        .extension()
        .is_some_and(|extension| BINARY_CODE.iter().any(|binary| extension == *binary))
    {
        return false;
    }
    if CODE_SUFFIXES.contains(name.as_str()) && !EXTENSION_ONLY.contains(&name.as_str()) {
        return true;
    }
    // Compound extensions and dotfiles share the same catalog as simple suffixes.
    name.match_indices('.')
        .any(|(at, _)| CODE_SUFFIXES.contains(&name[at + 1..]))
}

pub(crate) fn is_script_file(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            [
                "ps1", "psm1", "psd1", "sh", "bash", "zsh", "fish", "bat", "cmd", "vbs",
            ]
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// Installable application packages (Linux distributions, Flatpak, Snap, Android).
/// Checked before archives: an Arch package ends with `.pkg.tar.zst`.
pub(crate) fn is_package_file(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".pkg.tar.zst", ".pkg.tar.xz", ".pkg.tar.gz"]
        .iter()
        .any(|suffix| name.ends_with(suffix))
        || std::path::Path::new(&name)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext,
                    "deb"
                        | "udeb"
                        | "rpm"
                        | "srpm"
                        | "apk"
                        | "appimage"
                        | "flatpak"
                        | "flatpakref"
                        | "flatpakrepo"
                        | "snap"
                )
            })
}

#[cfg(test)]
#[path = "file_types/tests/code.rs"]
mod tests;
