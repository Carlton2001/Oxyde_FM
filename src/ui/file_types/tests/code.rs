use super::*;
use crate::ui::{
    components::icons::{get_icon_type, get_preview_type, IconType, PreviewType},
    date_groups::FileFamily,
};
use oxyde_platform_api::models::FileEntry;

#[test]
fn languages_and_variants_share_code_group_icon_and_text_preview() {
    for name in [
        "main.hs",
        "main.lhs",
        "build.gradle",
        "main.d",
        "main.pas",
        "main.tcl",
        "main.as",
        "main.applescript",
        "main.mm",
        "main.cc",
        "main.cxx",
        "main.hh",
        "main.pyi",
        "main.pyx",
        "main.pm",
        "build.sbt",
        "main.scala",
        "main.erl",
        "main.lisp",
        "View.XAML",
        "schema.XML",
        "Gemfile",
        "GNUmakefile",
        "Cargo.lock",
        "page.html.erb",
        "Cargo.toml",
        "settings.ini",
        "Dockerfile",
        ".env.local",
        "build.kts",
        "main.zig",
        "flake.nix",
        "App.svelte",
        "main.tf",
        "query.graphql",
    ] {
        let file = FileEntry {
            name: name.into(),
            ..Default::default()
        };
        assert!(is_code_file(name), "{name}");
        assert_eq!(FileFamily::for_file(&file), FileFamily::Code, "{name}");
        assert!(
            matches!(
                get_icon_type(name, false, None, false, false),
                IconType::FileCode
            ),
            "{name}"
        );
        assert_eq!(get_preview_type(name), PreviewType::Text, "{name}");
    }
}

#[test]
fn grammar_inventory_is_covered_without_changing_plain_or_unknown_files() {
    // Other families keep these: shortcuts, keys, logs, MapInfo tables, Director
    // movies, and manual sections, which would also catch `libfoo.so.1`.
    const ELSEWHERE: &[&str] = &[
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "dir", "log", "pub", "tab", "url",
    ];
    let syntect = syntect::parsing::SyntaxSet::load_defaults_newlines();
    let bat = two_face::syntax::extra_newlines();
    for syntax in syntect.syntaxes().iter().chain(bat.syntaxes()) {
        if syntax.name == "Plain Text" {
            continue;
        }
        for extension in syntax.file_extensions.iter().filter(|extension| {
            let extension = extension.to_ascii_lowercase();
            !BINARY_CODE.contains(&extension.as_str()) && !ELSEWHERE.contains(&extension.as_str())
        }) {
            assert!(
                is_code_file(&format!("probe.{extension}")),
                "{}: {extension}",
                syntax.name
            );
        }
    }
    for name in [
        "notes.txt",
        "data.bin",
        "report.pdf",
        "README",
        "file.unknown",
        "config",
        "build",
        "module.wasm",
        "image.fasl",
        "disk.vhd",
        "mail.msg",
        "release.sig",
        "texture.dds",
        "clip.mts",
        "libfoo.so.1",
        "shortcut.url",
        "id_ed25519.pub",
        "app.log",
        "task",
        "help",
    ] {
        assert!(!is_code_file(name), "{name}");
    }
}

#[test]
fn document_and_image_formats_keep_their_primary_family() {
    for (name, expected) in [
        ("image.svg", FileFamily::Images),
        ("README.md", FileFamily::Documents),
    ] {
        assert_eq!(
            FileFamily::for_file(&FileEntry {
                name: name.into(),
                ..Default::default()
            }),
            expected
        );
    }
}

#[test]
fn powershell_modules_and_manifests_are_previewable_scripts() {
    for name in [
        "profile.ps1",
        "module.PSM1",
        "module.psd1",
        "run.sh",
        "run.bat",
    ] {
        let file = FileEntry {
            name: name.into(),
            ..Default::default()
        };
        assert_eq!(FileFamily::for_file(&file), FileFamily::Scripts, "{name}");
        assert_eq!(get_preview_type(name), PreviewType::Text, "{name}");
    }
    assert_eq!(
        FileFamily::for_file(&FileEntry {
            name: "style.scss".into(),
            ..Default::default()
        }),
        FileFamily::Code
    );
}
