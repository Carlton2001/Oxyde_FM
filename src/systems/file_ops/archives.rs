//! What the engine carries for archives without knowing their types.
use std::any::Any;
use std::sync::Arc;

/// Data an operation carries for the archive side, opaque to the engine: the password a
/// new archive or a rebuild encrypts with. Clones share the value; `Debug` shows none of it.
#[derive(Clone, Default)]
pub struct ArchiveContext(Option<Arc<dyn Any + Send + Sync>>);

impl ArchiveContext {
    pub fn new<T: Any + Send + Sync>(value: T) -> Self {
        Self(Some(Arc::new(value)))
    }

    /// The value, when it is a `T`.
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.0.as_deref()?.downcast_ref()
    }
}

impl std::fmt::Debug for ArchiveContext {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(if self.0.is_some() {
            "ArchiveContext(..)"
        } else {
            "ArchiveContext(None)"
        })
    }
}
