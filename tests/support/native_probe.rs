use std::path::PathBuf;
use std::process::Command;

thread_local! {
    static PROBE: std::cell::RefCell<Option<(tempfile::TempDir, PathBuf)>> = const { std::cell::RefCell::new(None) };
}
// Each test thread owns its fixture and removes it after the last child exits.
pub fn executable() -> PathBuf {
    PROBE.with(|probe| {
        let mut probe = probe.borrow_mut();
        let (_, path) = probe.get_or_insert_with(|| {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("sandbox-probe.exe");
            // Both the native library and the public suite compile this module.
            // Resolve its sibling at compile time, independent of the manifest and cwd.
            let source = directory.path().join("sandbox_probe.rs");
            std::fs::write(&source, include_bytes!("sandbox_probe.rs")).unwrap();
            let mut command = Command::new("rustc");
            command
                .args(["--edition=2021", "-C", "panic=abort", "-O"])
                .arg(&source)
                .arg("-o")
                .arg(&path);
            // Other tests can hold an inheritance interval while this thread
            // compiles its fixture. Compilation must obey the same launch lock.
            let status = super::spawn(command).unwrap().wait().unwrap();
            assert!(
                status.success(),
                "native sandbox fixture compilation failed"
            );
            (directory, path)
        });
        path.clone()
    })
}
pub fn command(mode: &str) -> Command {
    let mut command = Command::new(executable());
    command.arg(mode);
    command
}
