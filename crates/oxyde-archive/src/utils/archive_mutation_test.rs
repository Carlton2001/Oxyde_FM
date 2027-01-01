//! Scoped fault injection for production archive mutation integration tests.
use std::{cell::RefCell, fs::File, io, path::Path};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    BeforeRebuild,
    BeforeOriginalCheck,
    AfterBackup,
    BeforeRollback,
    BeforeBackupRemoval,
    CacheWritten,
    BrokerBeforeSourceRead,
    /// A whole index is about to be asked to a worker, none being kept.
    BeforeIndexWorker,
    /// A block was written of a file kept until its end, for it might have been a link.
    KeptBlockWritten,
    /// A decoded file is on its device: the first path is the file, the second its root.
    OutputDurable,
    /// A view's file was handed to its device, whose cache was not waited for.
    OutputWrittenBack,
    /// A decoded file is complete, on every system: same paths as `OutputDurable`.
    OutputComplete,
    /// A symbolic link of the archive was created: same paths.
    LinkCreated,
}
type Hook = Box<dyn FnMut(Stage, &Path, &Path) -> io::Result<()>>;
thread_local! { static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) }; }
#[doc(hidden)]
pub fn with_hook_for_tests<T>(
    hook: impl FnMut(Stage, &Path, &Path) -> io::Result<()> + 'static,
    run: impl FnOnce() -> T,
) -> T {
    struct Reset(Option<Hook>);
    impl Drop for Reset {
        fn drop(&mut self) {
            HOOK.with(|hook| *hook.borrow_mut() = self.0.take());
        }
    }
    let _reset = Reset(HOOK.with(|current| current.replace(Some(Box::new(hook)))));
    run()
}
type OutputHook = Box<dyn FnMut(&mut File) -> io::Result<()>>;
thread_local! { static OUTPUT: RefCell<Option<OutputHook>> = const { RefCell::new(None) }; }
/// `hook` gets each new archive that holds links, whole and not read again yet.
#[doc(hidden)]
pub fn with_encoded_hook_for_tests<T>(
    hook: impl FnMut(&mut File) -> io::Result<()> + 'static,
    run: impl FnOnce() -> T,
) -> T {
    struct Reset(Option<OutputHook>);
    impl Drop for Reset {
        fn drop(&mut self) {
            OUTPUT.with(|hook| *hook.borrow_mut() = self.0.take());
        }
    }
    let _reset = Reset(OUTPUT.with(|current| current.replace(Some(Box::new(hook)))));
    run()
}
#[cfg(not(test))]
pub(crate) fn encoded(output: &mut File) -> io::Result<()> {
    OUTPUT.with(|hook| match hook.borrow_mut().as_mut() {
        Some(hook) => hook(output),
        None => Ok(()),
    })
}
#[cfg(not(test))]
pub(crate) fn checkpoint(stage: Stage, first: &Path, second: &Path) -> io::Result<()> {
    HOOK.with(|hook| match hook.borrow_mut().as_mut() {
        Some(hook) => hook(stage, first, second),
        None => Ok(()),
    })
}
