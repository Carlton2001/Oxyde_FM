//! What keeps the answers of an iPhone in order. It breaks a transfer nobody reads for five
//! seconds, and from then on gives each request the answer to the one before, whatever the
//! program that asks: a photo comes with the content of another. Neither cancelling nor
//! opening it again puts it right, only plugging it in again.
use super::mtp::{is_lost, DEVICE_INFO, STORAGES};
use super::session::Session;
use super::worker;
use std::io;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

/// How long a piece of a file may be kept before the next ones are read without waiting.
const PATIENCE: Duration = Duration::from_secs(3);

/// Tells how long each piece of a transfer is kept by who receives it.
pub(super) struct Kept {
    moves: Sender<()>,
    answers: Receiver<bool>,
}

impl Kept {
    /// What `receive` returns, and whether pieces were lost meanwhile. No other thread reads
    /// the transfer once this returns.
    pub(super) fn during<T>(&self, receive: impl FnOnce() -> T) -> (T, bool) {
        let _ = self.moves.send(());
        let received = receive();
        let _ = self.moves.send(());
        (received, self.answers.recv().unwrap_or(true))
    }
}

/// Runs `transfer`. While it keeps a piece too long, `lose` reads the next ones on another
/// thread, one at each call, and returns false after the last: cancelling the transfer would
/// only reach the iPhone once its stream is closed.
pub(super) fn watched<T>(
    patience: Option<Duration>,
    mut lose: impl FnMut() -> bool + Send,
    transfer: impl FnOnce(&Kept) -> T,
) -> T {
    let patience = patience.unwrap_or(PATIENCE);
    std::thread::scope(|scope| {
        let (moves, moved) = channel();
        let (answer, answers) = channel();
        scope.spawn(move || {
            while moved.recv().is_ok() {
                let mut late = false;
                let mut left = patience;
                while let Err(RecvTimeoutError::Timeout) = moved.recv_timeout(left) {
                    late = true;
                    left = match lose() {
                        true => Duration::ZERO,
                        false => Duration::MAX,
                    };
                }
                if answer.send(late).is_err() {
                    return;
                }
            }
        });
        let kept = Kept { moves, answers };
        transfer(&kept)
    })
}

/// Whether `answer` is one to `operation`: the storages are a count and as many numbers, the
/// device tells its version of the protocol, then much more.
fn answers(operation: u32, answer: &[u8]) -> bool {
    let count = answer.first_chunk().map(|count| u32::from_le_bytes(*count));
    let storages = count.is_some_and(|count| answer.len() as u64 == 4 + 4 * u64::from(count));
    match operation {
        STORAGES => storages,
        _ => !storages && answer.len() > 8,
    }
}

impl Session {
    /// Whether the device answers what it is asked, as far as it tells. The order of these
    /// requests shows a delay of one to three answers.
    pub(super) fn in_step(&self) -> bool {
        [STORAGES, DEVICE_INFO, DEVICE_INFO, STORAGES]
            .into_iter()
            .all(|operation| match self.request(operation, &[]) {
                Ok(answer) => answers(operation, &answer),
                Err(error) => {
                    log::debug!("No answer on its state from the device: {error}");
                    !is_lost(&error)
                }
            })
    }

    /// The error of a device that is no longer in step, which the interface then leaves out.
    pub(super) fn out_of_step(&self) -> io::Error {
        log::warn!("The iPhone gives the answers of other requests: it is to be plugged in again");
        let lost = self.id.clone();
        worker::close(move |id| id == lost);
        super::changed();
        super::wake();
        lost_step()
    }
}

pub(super) fn lost_step() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotConnected,
        "The device gives the answers of other requests",
    )
}

#[cfg(test)]
#[path = "tests/patience.rs"]
mod tests;
