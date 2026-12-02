//! Compiles `vendor/syntaxes` into `vendor/syntaxes/extra-syntaxes.packdump` and writes
//! the notices of the two-face grammars, or with `--check` verifies that both are current.
use std::{path::Path, process::ExitCode};
use syntect::parsing::{SyntaxDefinition, SyntaxSet};

const GRAMMARS: [(&str, &str); 1] = [("PowerShell", "PowerShell.sublime-syntax")];
const DUMP: &str = "extra-syntaxes.packdump";
const NOTICES: &str = "two-face-NOTICES.md";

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
    // The application keeps them in a set of their own: their links must resolve there.
    let mut builder = SyntaxSet::new().into_builder();
    for (_, _, syntax) in &syntaxes {
        builder.add(syntax.clone());
    }
    let unlinked = builder.build().find_unlinked_contexts();
    if !unlinked.is_empty() {
        return Err(format!("Unresolved contexts: {unlinked:?}"));
    }
    Ok(syntaxes)
}

/// The licenses two-face embeds for its grammars, those that require a notice.
fn notices() -> String {
    let mut notices = format!(
        "# two-face grammar notices\n\n\
         Oxyde embeds the grammars bat curates through `two-face` {}. These are the \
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

fn run(check: bool) -> Result<(), String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/syntaxes");
    let syntaxes = compile(&folder)?;
    let dump = folder.join(DUMP);
    let notices_path = folder.join(NOTICES);
    if check {
        let written = std::fs::read_to_string(&notices_path)
            .map_err(|error| format!("Cannot read {NOTICES}: {error}"))?;
        if written != notices() {
            return Err(format!(
                "{NOTICES} is out of date: run this tool without --check"
            ));
        }
        let embedded: ExtraSyntaxes = syntect::dumps::from_dump_file(&dump)
            .map_err(|error| format!("Cannot read {DUMP}: {error}"))?;
        // Definitions hold hash maps, so equal dumps can differ byte for byte.
        if embedded != syntaxes {
            return Err(format!(
                "{DUMP} is out of date: run this tool without --check"
            ));
        }
        println!("{DUMP} and {NOTICES} are current");
    } else {
        std::fs::write(&notices_path, notices())
            .map_err(|error| format!("Cannot write {NOTICES}: {error}"))?;
        println!("Wrote {}", notices_path.display());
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
