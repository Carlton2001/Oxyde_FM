//! The drag-extract protocol of Ark, which Dolphin and Plasma's desktop follow: dropped on
//! them, a drag naming this service is asked to write its files into the folder they give.
//! They read a URI list while hovered and give up on one not written yet.
use crate::platform::{DragExtraction, DRAG_EXTRACTION_TYPES};
use std::sync::{Arc, OnceLock};

struct Requested(Box<dyn Fn(String) + Send + Sync>);

#[zbus::interface(name = "org.kde.ark.DndExtract")]
impl Requested {
    #[zbus(name = "extractSelectedFilesTo")]
    fn extract_selected_files_to(&self, destination: String) {
        (self.0)(destination)
    }
}

pub(super) fn serve(requested: Box<dyn Fn(String) + Send + Sync>) -> DragExtraction {
    let path = format!(
        "/io/github/Carlton2001/Oxyde/DragExtraction/{}",
        uuid::Uuid::new_v4().simple()
    );
    // The connection lives with the answers, and closes with them.
    let connection = Arc::new(OnceLock::new());
    let (served, at) = (connection.clone(), path.clone());
    std::thread::spawn(move || {
        let built = zbus::blocking::connection::Builder::session()
            .and_then(|builder| builder.serve_at(at, Requested(requested)))
            .and_then(|builder| builder.build());
        match built {
            Ok(built) => {
                let _ = served.set(built);
            }
            Err(error) => log::warn!("Cannot answer a drag's extraction requests: {error}"),
        }
    });
    Box::new(move |kind| {
        // Asked at the drop, long after the connection was made.
        let connection: &zbus::blocking::Connection = connection.get()?;
        let [service, object] = DRAG_EXTRACTION_TYPES;
        if kind == service {
            connection
                .unique_name()
                .map(|name| name.as_bytes().to_vec())
        } else {
            (kind == object).then(|| path.as_bytes().to_vec())
        }
    })
}

#[cfg(test)]
#[path = "linux_drag_extraction/tests/drag_extraction.rs"]
mod tests;
