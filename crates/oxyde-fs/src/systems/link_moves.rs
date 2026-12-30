//! Move one link between held parents, for a Move and its Undo/Redo.
use crate::platform::{platform, LinkTarget};
use std::{fmt, fs::File, io, path::Path};

/// The link is at its destination, and its source could not be removed.
#[derive(Debug)]
pub(crate) struct SourceKept {
    pub created: File,
    pub error: io::Error,
    /// Where the new link is, and why it stays.
    detail: String,
}
impl fmt::Display for SourceKept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}; {}", self.error, self.detail)
    }
}
impl std::error::Error for SourceKept {}

pub(crate) fn source_kept(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<SourceKept>())
}

/// Why a link did not move.
#[derive(Debug)]
pub(crate) struct NotMoved {
    pub error: io::Error,
    /// The destination refused it. Otherwise its source did, or it is not known.
    pub by_destination: bool,
}
impl From<io::Error> for NotMoved {
    fn from(error: io::Error) -> Self {
        Self {
            error,
            by_destination: false,
        }
    }
}
fn by_destination(error: io::Error) -> NotMoved {
    NotMoved {
        error,
        by_destination: true,
    }
}

/// `try_move_link`, for those who treat both sides alike.
pub(crate) fn move_link(
    source_parent: &File,
    source: &Path,
    destination_parent: &File,
    destination: &Path,
    target: &LinkTarget,
    replace: bool,
    verify: &mut dyn FnMut(&File) -> io::Result<()>,
) -> io::Result<File> {
    try_move_link(
        source_parent,
        source,
        destination_parent,
        destination,
        target,
        replace,
        verify,
    )
    .map_err(|refused| refused.error)
}

/// Rename the link on one volume; across volumes, recreate it then remove the
/// source. `verify` accepts only the expected source link, before and after. Fails with
/// `SourceKept` when both stay.
pub(crate) fn try_move_link(
    source_parent: &File,
    source: &Path,
    destination_parent: &File,
    destination: &Path,
    target: &LinkTarget,
    replace: bool,
    verify: &mut dyn FnMut(&File) -> io::Result<()>,
) -> Result<File, NotMoved> {
    verify(&platform().track_source_item(source_parent, source)?)?;
    match platform().rename_link(
        source_parent,
        source,
        destination_parent,
        destination,
        replace,
    ) {
        Ok(moved) => {
            // A link substituted after the check is put back under its own name.
            if let Err(error) = verify(&moved) {
                if let Err(restore) = platform().rename_link(
                    destination_parent,
                    destination,
                    source_parent,
                    source,
                    false,
                ) {
                    return Err(io::Error::new(
                        error.kind(),
                        format!("{error}; link left at {}: {restore}", destination.display()),
                    )
                    .into());
                }
                return Err(error.into());
            }
            Ok(moved)
        }
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            let created = platform()
                .create_link(destination_parent, destination, target, replace)
                .map_err(by_destination)?;
            if let Err(error) = platform().remove_link(source_parent, source, verify) {
                // Undo the new link unless it already replaced the destination.
                let undone = if replace {
                    Err(io::Error::other("it replaced the destination"))
                } else {
                    // A failure here is reported with the removal error, never instead of it.
                    crate::models::transaction::HistoryFileIdentity::from_file(&created).and_then(
                        |identity| {
                            platform().remove_link(
                                destination_parent,
                                destination,
                                &mut |current| {
                                    if identity.matches(current)? {
                                        Ok(())
                                    } else {
                                        Err(io::Error::other("Destination link changed"))
                                    }
                                },
                            )
                        },
                    )
                };
                return Err(match undone {
                    Ok(()) => error.into(),
                    Err(kept) => {
                        let detail = format!("copy kept at {}: {kept}", destination.display());
                        io::Error::new(
                            error.kind(),
                            SourceKept {
                                created,
                                error,
                                detail,
                            },
                        )
                        .into()
                    }
                });
            }
            Ok(created)
        }
        // The source may be moved: the destination refused. Linux opens any item, but its
        // links are all asked about, whichever side it was.
        Err(error)
            if error.kind() == io::ErrorKind::PermissionDenied
                && platform().open_rename_item(source_parent, source).is_ok() =>
        {
            Err(by_destination(error))
        }
        Err(error) => Err(error.into()),
    }
}
