use super::*;

#[test]
fn a_program_replaced_while_it_runs_starts_its_workers_from_the_new_one() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("oxyde");
    let replaced = folder.path().join("oxyde (deleted)");
    // Removed, and nothing in its place.
    assert_eq!(installed(replaced.clone()), replaced);
    std::fs::write(&program, b"new").unwrap();
    assert_eq!(installed(program.clone()), program);
    assert_eq!(installed(replaced.clone()), program);
    // A program may really have that name.
    std::fs::write(&replaced, b"other").unwrap();
    assert_eq!(installed(replaced.clone()), replaced);
}

/// The kernel's own text, for a program replaced as a package manager does.
#[test]
fn the_kernel_names_a_replaced_program_as_expected() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("sleep");
    std::fs::copy("/usr/bin/sleep", &program).unwrap();
    let mut child = loop {
        match std::process::Command::new(&program).arg("30").spawn() {
            // Another test forked while the copy was open for writing.
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(5))
            }
            child => break child.unwrap(),
        }
    };
    let update = folder.path().join("update");
    std::fs::copy("/usr/bin/sleep", &update).unwrap();
    std::fs::rename(&update, &program).unwrap();
    let running = std::fs::read_link(format!("/proc/{}/exe", child.id()));
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(installed(running.unwrap()), program.canonicalize().unwrap());
}
