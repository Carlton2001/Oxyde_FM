//! The package identities of workers, used again once their worker has ended. A computer up for
//! two days was seen to refuse every new one (0x800705AA) until it restarted, for a cause not
//! found, while it still took those in use: with one per worker, no archive nor preview opened.
//!
//! Nothing passes from a worker to the next: the profile (folder, registry, firewall entry) is
//! deleted before the first instruction, and the named objects go with the process.
use std::sync::{Mutex, PoisonError};
use uuid::Uuid;
use windows::Win32::Foundation::ERROR_ALREADY_EXISTS;

/// The identities no worker has, never more than the most workers alive at once.
pub(super) struct Reserve(Mutex<Vec<Uuid>>);

impl Reserve {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// Registers, with `create`, the profile of a free identity. One whose profile is still
    /// there is given up for a new one.
    pub(super) fn register<T>(
        &'static self,
        mut create: impl FnMut(&str) -> windows::core::Result<T>,
    ) -> windows::core::Result<(Identity, T)> {
        let free = self.free().pop();
        let identity = self.identity(free.unwrap_or_else(Uuid::new_v4));
        match create(&identity.moniker()) {
            Err(error) if error.code() == ERROR_ALREADY_EXISTS.to_hresult() => {}
            created => return created.map(|profile| (identity, profile)),
        }
        let identity = self.identity(Uuid::new_v4());
        create(&identity.moniker()).map(|profile| (identity, profile))
    }

    fn identity(&'static self, id: Uuid) -> Identity {
        Identity {
            id,
            reserve: self,
            registered: true,
            running: false,
        }
    }

    fn free(&self) -> std::sync::MutexGuard<'_, Vec<Uuid>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The identity of one worker. It goes back to the reserve only when nothing can be left of
/// that worker; otherwise it is given up for good.
pub(super) struct Identity {
    id: Uuid,
    reserve: &'static Reserve,
    /// Its profile may still be there.
    pub(super) registered: bool,
    /// Its process may not have ended.
    pub(super) running: bool,
}

impl Identity {
    pub(super) fn moniker(&self) -> String {
        format!("Oxyde.Archive.{}", self.id)
    }
}

impl Drop for Identity {
    fn drop(&mut self) {
        if !self.registered && !self.running {
            self.reserve.free().push(self.id);
        }
    }
}

#[cfg(test)]
#[path = "tests/identities.rs"]
mod tests;
