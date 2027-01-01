//! Admission for UI previews. Waiting jobs do not occupy a worker thread.
//! Permits stay inside blocking work until it really exits, even if its caller drops.
use std::fmt::Display;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

const MAX_STILL_JOBS: usize = 4;
/// More than the Shell processes: icons already on disk pass while others are made.
const MAX_ICON_JOBS: usize = 6;
/// Thumbnails read back from the disk cache, a millisecond or two each.
const MAX_CACHED_JOBS: usize = 4;
const MAX_VIDEO_JOBS: usize = 1;
/// A hover read stuck in the system (unreachable share, named pipe) gives its
/// slot back after this delay, longer than the workers' own 15 s timeout.
const HOVER_DEADLINE: Duration = Duration::from_secs(20);
/// Stuck hover reads tolerated at once: each holds a spare permit until its
/// thread returns; past them, the slot waits for the read as before.
const MAX_STUCK_HOVER_JOBS: usize = 4;

#[derive(Clone, Default)]
pub(crate) struct Cancellation {
    cancelled: Arc<AtomicBool>,
    changed: Arc<Notify>,
}

impl Cancellation {
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.changed.notify_waiters();
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub(crate) async fn cancelled(&self) {
        let mut notified = Box::pin(self.changed.notified());
        // Register before inspecting the flag: cancel must not be lost between them.
        notified.as_mut().enable();
        if !self.is_cancelled() {
            notified.await;
        }
    }
}

#[derive(Clone)]
struct PreviewQueue {
    slots: Arc<Semaphore>,
}

impl PreviewQueue {
    fn new(limit: usize) -> Self {
        Self {
            slots: Arc::new(Semaphore::new(limit)),
        }
    }

    async fn admit(
        &self,
        cancellation: Option<&Cancellation>,
    ) -> Result<Option<OwnedSemaphorePermit>, String> {
        let acquire = Box::pin(self.slots.clone().acquire_owned());
        let permit = if let Some(cancellation) = cancellation {
            match futures::future::select(acquire, Box::pin(cancellation.cancelled())).await {
                futures::future::Either::Left((permit, _)) => permit,
                futures::future::Either::Right(_) => return Ok(None),
            }
        } else {
            acquire.await
        }
        .map_err(|error| format!("Preview admission failed: {error}"))?;
        if cancellation.is_some_and(Cancellation::is_cancelled) {
            return Ok(None);
        }
        Ok(Some(permit))
    }

    async fn run<T, E>(
        &self,
        runtime: Handle,
        cancellation: Option<Cancellation>,
        work: impl FnOnce() -> Result<T, E> + Send + 'static,
    ) -> Result<Option<T>, String>
    where
        T: Send + 'static,
        E: Display + Send + 'static,
    {
        let Some(permit) = self.admit(cancellation.as_ref()).await? else {
            return Ok(None);
        };
        runtime
            .spawn_blocking(move || {
                // Do not hold this permit in the awaiting future: dropping a join handle
                // cannot stop native work that has started.
                let _permit = permit;
                if cancellation
                    .as_ref()
                    .is_some_and(Cancellation::is_cancelled)
                {
                    return Ok(None);
                }
                work().map(Some).map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| format!("Preview worker failed: {error}"))?
    }
}

impl PreviewQueue {
    /// Runs `work` like `run` without cancellation, but past `deadline` gives the
    /// slot back when `spares` has room: the work keeps running and holds a spare.
    /// A caller that drops this future changes nothing to that.
    async fn run_with_deadline<T, E>(
        &self,
        runtime: Handle,
        deadline: Duration,
        spares: &Arc<Semaphore>,
        work: impl FnOnce() -> Result<T, E> + Send + 'static,
    ) -> Result<T, String>
    where
        T: Send + 'static,
        E: Display + Send + 'static,
    {
        let Some(permit) = self.admit(None).await? else {
            return Err("Preview job cancelled".into());
        };
        // Only the work holds the permit: the watch sees it gone once the work returns.
        let held = Arc::new(Mutex::new(permit));
        let watched = Arc::downgrade(&held);
        let job = runtime.spawn_blocking(move || {
            let _held = held;
            work().map_err(|error| error.to_string())
        });
        // A task of its own, as closing the tooltip drops this future while the read
        // goes on. GPUI polls this future outside Tokio: the timer runs inside it too.
        let spares = spares.clone();
        let watch = runtime.spawn(async move {
            loop {
                tokio::time::sleep(deadline).await;
                let Some(held) = watched.upgrade() else {
                    return false;
                };
                if let Ok(spare) = spares.clone().try_acquire_owned() {
                    let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
                    drop(std::mem::replace(&mut *held, spare));
                    return true;
                }
            }
        });
        let result = match futures::future::select(job, watch).await {
            futures::future::Either::Left((result, watch)) => {
                watch.abort();
                result
            }
            futures::future::Either::Right((Ok(true), _)) => {
                return Err(format!(
                    "PreviewWorkerTimeout: Hover preview still reading after {deadline:?}"
                ));
            }
            futures::future::Either::Right((_, job)) => job.await,
        };
        result.map_err(|error| format!("Preview worker failed: {error}"))?
    }
}

fn still_queue() -> &'static PreviewQueue {
    static QUEUE: OnceLock<PreviewQueue> = OnceLock::new();
    QUEUE.get_or_init(|| PreviewQueue::new(MAX_STILL_JOBS))
}

fn video_queue() -> &'static PreviewQueue {
    static QUEUE: OnceLock<PreviewQueue> = OnceLock::new();
    QUEUE.get_or_init(|| PreviewQueue::new(MAX_VIDEO_JOBS))
}

fn media_queue() -> &'static PreviewQueue {
    static QUEUE: OnceLock<PreviewQueue> = OnceLock::new();
    QUEUE.get_or_init(|| PreviewQueue::new(2))
}

/// Long-lived Viewer playback must not occupy still-preview or hover-video slots.
pub(crate) fn load_media<T, E>(
    cancellation: Cancellation,
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> impl Future<Output = Result<Option<T>, String>> + Send
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    let runtime =
        Handle::try_current().map_err(|error| format!("Preview runtime unavailable: {error}"));
    async move { media_queue().run(runtime?, Some(cancellation), work).await }
}

fn icon_queue() -> &'static PreviewQueue {
    static QUEUE: OnceLock<PreviewQueue> = OnceLock::new();
    QUEUE.get_or_init(|| PreviewQueue::new(MAX_ICON_JOBS))
}

/// Explicit Viewer requests must not wait behind a directory's thumbnails.
pub(crate) fn load_viewer<T, E>(
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> impl Future<Output = Result<T, String>> + Send
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    static QUEUE: OnceLock<PreviewQueue> = OnceLock::new();
    load_on(QUEUE.get_or_init(|| PreviewQueue::new(1)), work)
}

/// Hover requests bypass bulk grid admissions, while sharing codec sessions.
/// A read that never returns does not stop the next hovers for good.
pub(crate) fn load_hover<T, E>(
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> impl Future<Output = Result<T, String>> + Send
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    static QUEUE: OnceLock<PreviewQueue> = OnceLock::new();
    static STUCK: OnceLock<Arc<Semaphore>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| PreviewQueue::new(1));
    let spares = STUCK.get_or_init(|| Arc::new(Semaphore::new(MAX_STUCK_HOVER_JOBS)));
    let runtime =
        Handle::try_current().map_err(|error| format!("Preview runtime unavailable: {error}"));
    async move {
        queue
            .run_with_deadline(runtime?, HOVER_DEADLINE, spares, work)
            .await
    }
}

/// Construct on the UI thread where main's Tokio handle is entered. The returned
/// future is lazy and Send, and can be polled by GPUI without a Tokio thread context.
pub(crate) fn load<T, E>(
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> impl Future<Output = Result<T, String>> + Send
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    load_on(still_queue(), work)
}

/// Thumbnails already on disk do not wait behind those being decoded.
pub(crate) fn load_cached<T, E>(
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> impl Future<Output = Result<T, String>> + Send
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    static QUEUE: OnceLock<PreviewQueue> = OnceLock::new();
    load_on(
        QUEUE.get_or_init(|| PreviewQueue::new(MAX_CACHED_JOBS)),
        work,
    )
}

/// Thumbnails of a phone, which answers one request at a time: one is read while the other
/// is decoded. The listing of a folder waits for two requests at most, and the files of the
/// computer for none.
pub(crate) fn load_portable<T, E>(
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> impl Future<Output = Result<T, String>> + Send
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    static QUEUE: OnceLock<PreviewQueue> = OnceLock::new();
    load_on(QUEUE.get_or_init(|| PreviewQueue::new(2)), work)
}

/// Native icons have their own bounded admission so document previews cannot
/// delay even memory/disk icon hits. The platform bounds its Shell requests itself.
pub(crate) fn load_icon<T, E>(
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> impl Future<Output = Result<T, String>> + Send
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    load_on(icon_queue(), work)
}

fn load_on<T, E>(
    queue: &'static PreviewQueue,
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> impl Future<Output = Result<T, String>> + Send
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    let runtime =
        Handle::try_current().map_err(|error| format!("Preview runtime unavailable: {error}"));
    async move {
        queue
            .run(runtime?, None, work)
            .await?
            .ok_or_else(|| "Preview job cancelled".into())
    }
}

pub(crate) fn load_video<T, E>(
    cancellation: Cancellation,
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> impl Future<Output = Result<Option<T>, String>> + Send
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    let runtime =
        Handle::try_current().map_err(|error| format!("Preview runtime unavailable: {error}"));
    async move { video_queue().run(runtime?, Some(cancellation), work).await }
}

#[cfg(test)]
#[path = "preview_jobs/tests/jobs.rs"]
mod tests;
