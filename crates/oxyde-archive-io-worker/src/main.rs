//! Headless archive codec executable. Keep UI and media DLL imports out of its
//! bootstrap: they are not required by the zero-capability archive sandbox.
// The test harness keeps its console.
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod archive_io_worker;

fn main() {
    archive_io_worker::run_if_requested();
}
