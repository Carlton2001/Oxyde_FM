//! Permanent deletion on a device, which has no trash.
use super::{failure, is_portable, text, Devices, Run};
use crate::models::error::{DeleteAccessDenied, DeleteBatchFailure};
use crate::platform::PortableSession;
use crate::systems::file_ops::FileOperation;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// Deletes the items of devices among `sources`. Returns the others with the outcome:
/// an item refused does not keep the rest.
pub(in super::super) fn remove(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
) -> (Vec<PathBuf>, Result<(), String>) {
    let (portable, others): (Vec<_>, Vec<_>) =
        sources.into_iter().partition(|source| is_portable(source));
    if portable.is_empty() {
        return (others, Ok(()));
    }
    let run = Run::new(op);
    run.planned(portable.len(), 0, 0);
    let mut devices = Devices::default();
    let mut failures = Vec::new();
    for source in &portable {
        if run.checkpoint().is_err() {
            break;
        }
        run.started(source);
        let path = text(source);
        let removed = devices
            .holding(path)
            .and_then(|device| match device.entry(path) {
                Ok(entry) => remove_tree(&run, device, path, entry.is_dir),
                Err(error) => Err(error),
            });
        match removed {
            // An item already gone is deleted too.
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                if run.cancel.load(Ordering::Relaxed) {
                    break;
                }
                log::warn!("Portable item not deleted: {error}");
                let detail = match error.kind() {
                    io::ErrorKind::PermissionDenied => {
                        DeleteAccessDenied { path: path.into() }.to_string()
                    }
                    _ => failure(error, || format!("Failed to delete {source:?}")),
                };
                failures.push(detail);
                op.lock().unwrap().item_failed(source);
            }
            _ => op.lock().unwrap().item_complete(source),
        }
        op.lock().unwrap().processed_files += 1;
    }
    let outcome = DeleteBatchFailure::summarize(portable.len(), failures);
    (others, outcome)
}

/// Item by item, so that a large folder can be paused or stopped.
fn remove_tree(
    run: &Run,
    device: &mut dyn PortableSession,
    path: &str,
    is_dir: bool,
) -> io::Result<()> {
    let mut pending = vec![(path.to_owned(), is_dir)];
    while let Some((path, listed)) = pending.pop() {
        run.checkpoint()?;
        if listed {
            let children = device.list(&path, &run.cancel)?;
            // The folder itself goes once emptied.
            pending.push((path, false));
            pending.extend(children.into_iter().map(|child| (child.path, child.is_dir)));
            continue;
        }
        match device.remove(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            removed => removed?,
        }
    }
    Ok(())
}
