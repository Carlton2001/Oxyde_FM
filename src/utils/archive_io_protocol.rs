pub use oxyde_archive_protocol::utils::archive_io_protocol::*;

thread_local! {
    static TEST_EXECUTABLE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Scoped integration-test injection; Windows production uses the dedicated
/// archive executable next to the application, never a local-codec fallback.
#[doc(hidden)]
pub fn with_worker_executable_for_tests<T>(path: &std::path::Path, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<std::path::PathBuf>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_EXECUTABLE.with(|value| *value.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(TEST_EXECUTABLE.with(|value| value.replace(Some(path.into()))));
    run()
}

#[doc(hidden)]
pub fn worker_executable() -> std::io::Result<std::path::PathBuf> {
    TEST_EXECUTABLE
        .with(|value| value.borrow().clone())
        .map_or_else(
            || {
                Ok(
                    std::env::current_exe()?.with_file_name(if cfg!(target_os = "windows") {
                        "oxyde-archive-io-worker.exe"
                    } else {
                        "oxyde-archive-io-worker"
                    }),
                )
            },
            Ok,
        )
}
