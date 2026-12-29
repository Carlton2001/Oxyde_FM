//! Programs among the files: ELF binaries, AppImages, scripts and desktop entries.
//! `xdg-open` runs none of them, so Oxyde asks first, then runs them as Nautilus and
//! Dolphin do: in their folder, on their own, without what Oxyde changed for itself.
mod detect;
mod environment;
mod launcher;
mod run;

pub(super) use detect::program_at;
pub(super) use run::{desktop_entry_at, run, show, show_entry};

#[cfg(test)]
#[path = "linux_programs/tests/programs.rs"]
mod tests;
