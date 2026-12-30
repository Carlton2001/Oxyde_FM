//! Programs among the files: ELF binaries, AppImages, scripts and desktop entries.
//! `xdg-open` runs none of them, so Oxyde asks first, then runs them as Nautilus and
//! Dolphin do: in their folder, on their own, without what Oxyde changed for itself.
mod detect;
mod environment;
mod launcher;
mod run;

pub(super) use detect::{link_at, program_at, programs_at};
pub(super) use run::{desktop_entry_at, run, show, show_entry};

/// The program at `path` that takes dropped files: one that may run as it is, and for a
/// desktop entry one whose command names files. A drop gives no permission. It waits for
/// a silent mount: the caller keeps one such read waiting, and starts no other beside it.
pub(super) fn drop_on(path: &std::path::Path) -> Option<crate::platform::DropOnFile> {
    detect::read_at(path)
        .filter(takes_files)
        .map(|program| crate::platform::DropOnFile::Program(Box::new(program)))
}

fn takes_files(program: &crate::platform::Program) -> bool {
    use crate::platform::ProgramKind;
    program.blocked.is_none()
        && !program.needs_permission
        && (program.kind != ProgramKind::DesktopEntry
            || program
                .launch
                .as_ref()
                .is_some_and(|launch| launch.files.is_some()))
}

#[cfg(test)]
#[path = "linux_programs/tests/programs.rs"]
mod tests;
