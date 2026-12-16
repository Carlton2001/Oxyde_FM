//! Writes the notices of the two-face grammars to `vendor/syntaxes`, or with
//! `--check` verifies that they are current.
use std::{path::Path, process::ExitCode};

const NOTICES: &str = "two-face-NOTICES.md";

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
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/syntaxes")
        .join(NOTICES);
    if check {
        let written = std::fs::read_to_string(&path)
            .map_err(|error| format!("Cannot read {NOTICES}: {error}"))?;
        if written != notices() {
            return Err(format!(
                "{NOTICES} is out of date: run this tool without --check"
            ));
        }
        println!("{NOTICES} is current");
    } else {
        std::fs::write(&path, notices())
            .map_err(|error| format!("Cannot write {NOTICES}: {error}"))?;
        println!("Wrote {}", path.display());
    }
    Ok(())
}

fn main() -> ExitCode {
    let check = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--check") => true,
        Some(_) => {
            eprintln!("Usage: syntax-notices [--check]");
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
