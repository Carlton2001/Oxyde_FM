//! Compiles `vendor/syntaxes` into `vendor/syntaxes/extra-syntaxes.packdump`, or with
//! `--check` verifies that the dump still matches its grammars.
use std::{path::Path, process::ExitCode};
use syntect::parsing::{SyntaxDefinition, SyntaxSet};

/// Upstream names, as SCSS links to named contexts in Sass.
const GRAMMARS: [(&str, &str); 3] = [
    ("Sass", "Sass.sublime-syntax"),
    ("SCSS", "SCSS.sublime-syntax"),
    ("PowerShell", "PowerShell.sublime-syntax"),
];
const DUMP: &str = "extra-syntaxes.packdump";

/// Name, BLAKE3 of the source grammar and its compiled definition.
type ExtraSyntaxes = Vec<(String, String, SyntaxDefinition)>;

fn compile(folder: &Path) -> Result<ExtraSyntaxes, String> {
    let mut syntaxes = ExtraSyntaxes::new();
    for (name, file) in GRAMMARS {
        let source = std::fs::read_to_string(folder.join(file))
            .map_err(|error| format!("Cannot read {file}: {error}"))?;
        let syntax = SyntaxDefinition::load_from_str(&source, true, Some(name))
            .map_err(|error| format!("Cannot compile {file}: {error}"))?;
        let hash = blake3::hash(source.as_bytes()).to_hex().to_string();
        syntaxes.push((name.to_owned(), hash, syntax));
    }
    // The application adds them to Syntect's defaults: their links must resolve there.
    let mut builder = SyntaxSet::load_defaults_newlines().into_builder();
    for (_, _, syntax) in &syntaxes {
        builder.add(syntax.clone());
    }
    builder.build();
    Ok(syntaxes)
}

fn run(check: bool) -> Result<(), String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/syntaxes");
    let syntaxes = compile(&folder)?;
    let dump = folder.join(DUMP);
    if check {
        let embedded: ExtraSyntaxes = syntect::dumps::from_dump_file(&dump)
            .map_err(|error| format!("Cannot read {DUMP}: {error}"))?;
        // Definitions hold hash maps, so equal dumps can differ byte for byte.
        if embedded != syntaxes {
            return Err(format!(
                "{DUMP} is out of date: run this tool without --check"
            ));
        }
        println!("{DUMP} matches its grammars");
    } else {
        syntect::dumps::dump_to_file(&syntaxes, &dump)
            .map_err(|error| format!("Cannot write {DUMP}: {error}"))?;
        println!("Wrote {}", dump.display());
    }
    Ok(())
}

fn main() -> ExitCode {
    let check = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--check") => true,
        Some(_) => {
            eprintln!("Usage: syntax-dump [--check]");
            return ExitCode::from(2);
        }
    };
    match run(check) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
