//! Permanent deletion on a device, which has no trash.
use super::{failure, is_portable, text, Devices, Run};
use crate::models::error::DeleteAccessDenied;
use crate::platform::PortableSession;
use crate::systems::file_ops::{delete::undeleted::Undeleted, FileOperation};
use crate::utils::portable_path;
use std::io;
use std::path::{Path, PathBuf};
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
    let undeleted = Undeleted::default();
    for (index, source) in portable.iter().enumerate() {
        if run.checkpoint().is_err() {
            break;
        }
        run.started(source);
        let path = text(source);
        let left = |path: &str, error: io::Error| {
            let detail = || match error.kind() {
                io::ErrorKind::PermissionDenied => {
                    DeleteAccessDenied { path: path.into() }.to_string()
                }
                _ => failure(clone(&error), || format!("Failed to delete {path:?}")),
            };
            undeleted.left(index, source, Path::new(path), &error, detail);
        };
        let mut emptied = true;
        let removed = devices
            .holding(path)
            .and_then(|device| match device.entry(path) {
                Ok(entry) => remove_tree(&run, device, path, entry.is_dir, &mut |path, error| {
                    emptied = false;
                    left(path, error);
                }),
                Err(error) => Err(error),
            });
        match removed {
            // An item already gone is deleted too.
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                if run.cancel.load(Ordering::Relaxed) {
                    break;
                }
                undeleted.ended_early();
                left(path, error);
                op.lock().unwrap().item_failed(source);
            }
            _ if emptied => op.lock().unwrap().item_complete(source),
            _ => op.lock().unwrap().item_failed(source),
        }
        op.lock().unwrap().processed_files += 1;
    }
    (others, undeleted.outcome(portable.len()))
}

fn clone(error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), error.to_string())
}

/// Item by item, so that a large folder can be paused or stopped. `refused` is told what the
/// device keeps; the folders that hold it stay, and the rest goes.
fn remove_tree(
    run: &Run,
    device: &mut dyn PortableSession,
    path: &str,
    is_dir: bool,
    refused: &mut dyn FnMut(&str, io::Error),
) -> io::Result<()> {
    let mut pending = vec![(path.to_owned(), is_dir)];
    while let Some((path, listed)) = pending.pop() {
        run.checkpoint()?;
        let removed = if listed {
            device.list(&path, &run.cancel).map(|children| {
                // The folder itself goes once emptied.
                pending.push((path.clone(), false));
                pending.extend(children.into_iter().map(|child| (child.path, child.is_dir)));
            })
        } else {
            device.remove(&path)
        };
        match removed {
            Ok(()) => {}
            Err(error) => match error.kind() {
                io::ErrorKind::NotFound => {}
                io::ErrorKind::NotConnected | io::ErrorKind::Interrupted => return Err(error),
                _ => {
                    // A device removes a folder with all it still holds.
                    pending.retain(|(other, _)| !portable_path::is_within(&path, other));
                    refused(&path, error);
                }
            },
        }
    }
    Ok(())
}
