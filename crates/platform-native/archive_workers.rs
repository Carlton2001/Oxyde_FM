//! Paths supplied by the test launcher. Compiled only with test-support.
use std::{cell::RefCell, path::PathBuf};

thread_local! {
    static LIST: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

pub(super) fn listing_override() -> Option<PathBuf> {
    LIST.with_borrow(Clone::clone)
}

pub struct ArchiveWorkers {
    pub list: PathBuf,
    pub io: PathBuf,
}

impl ArchiveWorkers {
    pub fn from_env() -> Self {
        fn worker(key: &str, name: &str) -> PathBuf {
            let path = PathBuf::from(std::env::var_os(key).unwrap_or_default());
            let expected = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            assert!(
                path.is_absolute() && path.is_file() && path.file_name() == Some(expected.as_ref()),
                "Missing or invalid {key} ({path:?}). Run tests via scripts/test_workers.py"
            );
            path
        }
        Self {
            list: worker(
                "OXYDE_TEST_ARCHIVE_LIST_WORKER",
                "oxyde-archive-list-worker",
            ),
            io: worker("OXYDE_TEST_ARCHIVE_IO_WORKER", "oxyde-archive-io-worker"),
        }
    }

    /// Install on the thread doing the actual work, including split RAR reads.
    pub fn run<T>(&self, action: impl FnOnce() -> T) -> T {
        struct Restore(Option<PathBuf>);
        impl Drop for Restore {
            fn drop(&mut self) {
                LIST.set(self.0.take());
            }
        }
        let _restore = Restore(LIST.replace(Some(self.list.clone())));
        oxyde_platform_api::utils::archive_io_protocol::with_worker_executable_for_tests(
            &self.io, action,
        )
    }
}
