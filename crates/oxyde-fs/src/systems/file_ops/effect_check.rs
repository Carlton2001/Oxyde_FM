//! What a deletion asks before it deletes, and asks again: what allowed it may have changed
//! while it waited in the queue, for the user, or at its own work.
use super::{FileOperation, FileOperationManager};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long an answer holds when nothing else is known to have changed, or ten times what it
/// took when that is more.
const HOLDS: Duration = Duration::from_secs(30);
const HOLDS_MOST: Duration = Duration::from_secs(300);

/// An error ends the operation before its next effect.
#[derive(Clone)]
pub struct EffectCheck {
    ask: Arc<dyn Fn() -> Result<(), String> + Send + Sync>,
    others: Arc<dyn Fn() -> u64 + Send + Sync>,
    last: Arc<Mutex<Option<Answer>>>,
}

struct Answer {
    result: Result<(), String>,
    /// As told before it was asked.
    others: u64,
    /// What the pauses lasted until then.
    paused: Duration,
    asked: Instant,
    took: Duration,
}

impl std::fmt::Debug for EffectCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EffectCheck")
    }
}

impl EffectCheck {
    /// `ask` is called on the operation's threads, and may block. `others`, called before each
    /// effect, changes with what Oxyde begins elsewhere: an answer given before holds no more.
    pub fn new(
        ask: impl Fn() -> Result<(), String> + Send + Sync + 'static,
        others: impl Fn() -> u64 + Send + Sync + 'static,
    ) -> Self {
        Self {
            ask: Arc::new(ask),
            others: Arc::new(others),
            last: Default::default(),
        }
    }

    /// Asks anew, whatever was answered. Blocking.
    pub fn ask(&self) -> Result<(), String> {
        (self.ask)()
    }

    fn answer(&self, paused: Duration) -> Result<(), String> {
        // The other workers wait for the answer one of them asks.
        let mut last = self.last.lock().unwrap_or_else(|error| error.into_inner());
        let others = (self.others)();
        if let Some(last) = last.as_ref() {
            let holds = last.asked.elapsed() < (last.took * 10).clamp(HOLDS, HOLDS_MOST);
            if last.result.is_err() || (last.paused, last.others) == (paused, others) && holds {
                return last.result.clone();
            }
        }
        let asked = Instant::now();
        let result = self.ask();
        *last = Some(Answer {
            result: result.clone(),
            others,
            paused,
            asked,
            took: asked.elapsed(),
        });
        result
    }

    fn refusal(&self) -> Option<String> {
        let last = self.last.lock().unwrap_or_else(|error| error.into_inner());
        last.as_ref()?.result.clone().err()
    }
}

impl FileOperationManager {
    /// Whether `op` may go on deleting: an error once its check refused. Blocking.
    pub(super) fn allowed(op: &Arc<Mutex<FileOperation>>) -> Result<(), String> {
        let (check, paused) = {
            let operation = op.lock().unwrap();
            let Some(check) = operation.effect_check.clone() else {
                return Ok(());
            };
            (check, operation.paused_total)
        };
        check.answer(paused)
    }

    /// What `op` was refused, which tells more than the stop it caused.
    pub(super) fn refused(op: &Arc<Mutex<FileOperation>>) -> Option<String> {
        let check = op.lock().unwrap().effect_check.clone();
        check?.refusal()
    }
}

#[cfg(test)]
#[path = "tests/effect_check.rs"]
mod tests;
