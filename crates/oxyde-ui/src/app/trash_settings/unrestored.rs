//! What a restoration left in the trash, for the notice that tells it.
use crate::i18n::Message;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::app) struct Unrestored {
    pub(in crate::app) restored: usize,
    pub(in crate::app) failed: usize,
    /// It ended before its last item.
    pub(in crate::app) stopped: bool,
    /// Paths and why each stays. Fewer than `failed` when there are many.
    pub(in crate::app) items: Vec<(String, String)>,
}

impl Unrestored {
    /// Items named; those beyond are counted.
    const NAMED: usize = 200;

    pub(in crate::app) fn new(
        restored: usize,
        stopped: bool,
        failures: impl Iterator<Item = (String, String)>,
    ) -> Self {
        let mut items: Vec<_> = failures.collect();
        let failed = items.len();
        items.truncate(Self::NAMED);
        Self {
            restored,
            failed,
            stopped,
            items,
        }
    }

    pub(in crate::app) fn notice(&self) -> (Message, String) {
        let detail = serde_json::to_string(self).unwrap_or_default();
        (Message::TrashRestoreSummary, detail)
    }

    pub(in crate::app) fn from_detail(detail: &str) -> Option<Self> {
        serde_json::from_str(detail).ok()
    }
}
