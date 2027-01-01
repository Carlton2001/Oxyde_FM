use super::*;
use std::pin::Pin;
use std::sync::atomic::AtomicUsize;
use std::sync::{mpsc, Condvar, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

/// Bounds what must happen, never how fast: a loaded machine may take long to schedule a thread.
const PATIENCE: Duration = Duration::from_secs(60);

/// Tests that admit through the global still queue run one at a time: a test
/// occupying every slot would otherwise find one taken.
static SATURATING: Mutex<()> = Mutex::new(());

#[test]
fn preview_jobs_viewer_and_hover_bypass_a_saturated_grid_queue() {
    let _saturating = SATURATING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let runtime = runtime();
    let occupied = still_queue()
        .slots
        .clone()
        .try_acquire_many_owned(MAX_STILL_JOBS as u32)
        .unwrap();
    let (metadata, hover, cached) = {
        let _entered = runtime.enter();
        (
            load_viewer(|| Ok::<_, String>(42)),
            load_hover(|| Ok::<_, String>(7)),
            load_cached(|| Ok::<_, String>(3)),
        )
    };
    let (metadata, hover, cached) = runtime.block_on(async {
        tokio::time::timeout(PATIENCE, futures::future::join3(metadata, hover, cached))
            .await
            .unwrap()
    });
    assert_eq!(metadata.unwrap(), 42);
    assert_eq!(hover.unwrap(), 7);
    assert_eq!(cached.unwrap(), 3);
    drop(occupied);
}

#[test]
fn preview_jobs_icons_bypass_saturated_previews_and_keep_their_own_limit() {
    let _saturating = SATURATING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let runtime = runtime();
    let occupied = still_queue()
        .slots
        .clone()
        .try_acquire_many_owned(MAX_STILL_JOBS as u32)
        .unwrap();
    let blocker = Blocker::default();
    let _release = ReleaseOnDrop(blocker.clone());
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let (started, received) = mpsc::channel();
    let mut jobs = Vec::new();
    for index in 0..MAX_ICON_JOBS + 1 {
        let blocker = blocker.clone();
        let active = active.clone();
        let peak = peak.clone();
        let started = started.clone();
        let job = {
            let _entered = runtime.enter();
            load_icon(move || {
                let count = active.fetch_add(1, Ordering::SeqCst) + 1;
                let _active = Active(active);
                peak.fetch_max(count, Ordering::SeqCst);
                started.send(index).unwrap();
                blocker.wait();
                Ok::<_, String>(index)
            })
        };
        // GPUI can poll these futures without an entered Tokio runtime.
        let mut job = Box::pin(job);
        assert!(poll_once(job.as_mut()).is_pending());
        jobs.push(job);
    }
    for _ in 0..MAX_ICON_JOBS {
        received.recv_timeout(PATIENCE).unwrap();
    }
    assert_eq!(active.load(Ordering::SeqCst), MAX_ICON_JOBS);
    assert!(matches!(
        received.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));

    // Saturated icon admission must not consume any still-preview slot either.
    drop(occupied);
    let still = {
        let _entered = runtime.enter();
        load(|| Ok::<_, String>(42))
    };
    assert_eq!(
        runtime
            .block_on(async { tokio::time::timeout(PATIENCE, still).await.unwrap() })
            .unwrap(),
        42
    );

    blocker.release();
    let outputs = runtime.block_on(async {
        tokio::time::timeout(PATIENCE, futures::future::join_all(jobs))
            .await
            .unwrap()
    });
    for (index, output) in outputs.into_iter().enumerate() {
        assert_eq!(output.unwrap(), index);
    }
    assert_eq!(peak.load(Ordering::SeqCst), MAX_ICON_JOBS);
    assert_eq!(icon_queue().slots.available_permits(), MAX_ICON_JOBS);
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(16)
        .enable_all()
        .build()
        .unwrap()
}

fn poll_once<F: Future>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(futures::task::noop_waker_ref()))
}

#[derive(Clone, Default)]
struct Blocker(Arc<(Mutex<bool>, Condvar)>);
impl Blocker {
    fn wait(&self) {
        let (lock, changed) = &*self.0;
        let mut released = lock.lock().unwrap();
        while !*released {
            released = changed.wait(released).unwrap();
        }
    }
    fn release(&self) {
        let (lock, changed) = &*self.0;
        *lock.lock().unwrap() = true;
        changed.notify_all();
    }
}
struct ReleaseOnDrop(Blocker);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release();
    }
}
struct Active(Arc<AtomicUsize>);
impl Drop for Active {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[test]
fn preview_jobs_bound_twelve_requests_and_leave_async_worker_available() {
    let runtime = runtime();
    let queue = PreviewQueue::new(MAX_STILL_JOBS);
    let blocker = Blocker::default();
    let _release = ReleaseOnDrop(blocker.clone());
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let (started, received) = mpsc::channel();
    let mut futures = Vec::new();
    for index in 0..12 {
        let blocker = blocker.clone();
        let active = active.clone();
        let peak = peak.clone();
        let started = started.clone();
        let mut future = Box::pin(queue.run(runtime.handle().clone(), None, move || {
            let count = active.fetch_add(1, Ordering::SeqCst) + 1;
            let _active = Active(active);
            peak.fetch_max(count, Ordering::SeqCst);
            started.send(index).unwrap();
            blocker.wait();
            Ok::<_, String>(index)
        }));
        assert!(poll_once(future.as_mut()).is_pending());
        futures.push(future);
    }
    for _ in 0..MAX_STILL_JOBS {
        received.recv_timeout(PATIENCE).unwrap();
    }
    assert_eq!(active.load(Ordering::SeqCst), MAX_STILL_JOBS);
    assert!(matches!(
        received.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    // A single async runtime worker still services unrelated work while all
    // preview slots are occupied by synchronous decoders.
    let (heartbeat, beat) = mpsc::channel();
    runtime.spawn(async move {
        heartbeat.send(()).unwrap();
    });
    beat.recv_timeout(PATIENCE).unwrap();
    blocker.release();
    let outputs = runtime.block_on(async {
        tokio::time::timeout(PATIENCE, futures::future::join_all(futures))
            .await
            .unwrap()
    });
    for (index, output) in outputs.into_iter().enumerate() {
        assert_eq!(output.unwrap(), Some(index));
    }
    assert_eq!(active.load(Ordering::SeqCst), 0);
    assert!(peak.load(Ordering::SeqCst) <= MAX_STILL_JOBS);
}

#[test]
fn preview_jobs_drop_waiter_never_runs_it_or_leaks_capacity() {
    let runtime = runtime();
    let queue = PreviewQueue::new(1);
    let occupied = queue.slots.clone().try_acquire_owned().unwrap();
    let called = Arc::new(AtomicBool::new(false));
    let worker_called = called.clone();
    let mut waiting = Box::pin(queue.run(runtime.handle().clone(), None, move || {
        worker_called.store(true, Ordering::SeqCst);
        Ok::<_, String>(())
    }));
    assert!(poll_once(waiting.as_mut()).is_pending());
    drop(waiting);
    drop(occupied);
    assert_eq!(
        runtime
            .block_on(queue.run(runtime.handle().clone(), None, || Ok::<_, String>(7)))
            .unwrap(),
        Some(7)
    );
    assert!(!called.load(Ordering::SeqCst));
}

#[test]
fn preview_jobs_cancel_waiting_video_closes_channel_without_free_slot() {
    let runtime = runtime();
    let queue = PreviewQueue::new(MAX_VIDEO_JOBS);
    let occupied = queue.slots.clone().try_acquire_owned().unwrap();
    let cancellation = Cancellation::default();
    let called = Arc::new(AtomicBool::new(false));
    let worker_called = called.clone();
    let (sender, receiver) = mpsc::channel::<()>();
    let mut waiting = Box::pin(queue.run(
        runtime.handle().clone(),
        Some(cancellation.clone()),
        move || {
            worker_called.store(true, Ordering::SeqCst);
            sender.send(()).unwrap();
            Ok::<_, String>(())
        },
    ));
    assert!(poll_once(waiting.as_mut()).is_pending());
    cancellation.cancel();
    let result = runtime.block_on(async { tokio::time::timeout(PATIENCE, waiting).await.unwrap() });
    assert_eq!(result.unwrap(), None);
    assert!(!called.load(Ordering::SeqCst));
    assert!(matches!(
        receiver.recv_timeout(PATIENCE),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    assert!(queue.slots.clone().try_acquire_owned().is_err());
    drop(occupied);
}

#[test]
fn preview_jobs_cancel_before_poll_does_not_start_work() {
    let runtime = runtime();
    let queue = PreviewQueue::new(1);
    let cancellation = Cancellation::default();
    cancellation.cancel();
    let result = runtime.block_on(queue.run(
        runtime.handle().clone(),
        Some(cancellation),
        || -> Result<(), String> {
            panic!("Cancelled work must never execute");
        },
    ));
    assert_eq!(result.unwrap(), None);
    assert_eq!(queue.slots.available_permits(), 1);
}

#[test]
fn preview_jobs_dropped_active_caller_keeps_slot_until_work_returns() {
    let runtime = runtime();
    let queue = PreviewQueue::new(1);
    let blocker = Blocker::default();
    let _release = ReleaseOnDrop(blocker.clone());
    let work_blocker = blocker.clone();
    let (started, received) = mpsc::channel();
    let mut active = Box::pin(queue.run(runtime.handle().clone(), None, move || {
        started.send(()).unwrap();
        work_blocker.wait();
        Ok::<_, String>(())
    }));
    assert!(poll_once(active.as_mut()).is_pending());
    received.recv_timeout(PATIENCE).unwrap();
    drop(active);
    assert!(queue.slots.clone().try_acquire_owned().is_err());
    blocker.release();
    let result = runtime.block_on(async {
        tokio::time::timeout(
            PATIENCE,
            queue.run(runtime.handle().clone(), None, || Ok::<_, String>(9)),
        )
        .await
        .unwrap()
    });
    assert_eq!(result.unwrap(), Some(9));
}

#[test]
fn preview_jobs_error_and_worker_panic_release_capacity() {
    let runtime = runtime();
    let queue = PreviewQueue::new(1);
    assert_eq!(
        runtime
            .block_on(queue.run(runtime.handle().clone(), None, || Err::<(), _>(
                "fixture decode error"
            )))
            .unwrap_err(),
        "fixture decode error"
    );
    let result =
        runtime.block_on(
            queue.run(runtime.handle().clone(), None, || -> Result<(), String> {
                panic!("injected preview worker panic");
            }),
        );
    assert!(result.unwrap_err().contains("Preview worker failed"));
    assert_eq!(
        runtime
            .block_on(queue.run(runtime.handle().clone(), None, || Ok::<_, String>(1)))
            .unwrap(),
        Some(1)
    );
}

#[test]
fn preview_jobs_local_loader_future_is_not_polled_before_admission() {
    let runtime = runtime();
    let queue = PreviewQueue::new(1);
    let occupied = queue.slots.clone().try_acquire_owned().unwrap();
    let polled = Arc::new(AtomicBool::new(false));
    let loader_polled = polled.clone();
    let loader = async move {
        loader_polled.store(true, Ordering::SeqCst);
        Ok::<_, String>(vec![1, 2, 3])
    };
    let mut job = Box::pin(queue.run(runtime.handle().clone(), None, move || {
        futures::executor::block_on(loader)
    }));
    assert!(poll_once(job.as_mut()).is_pending());
    assert!(!polled.load(Ordering::SeqCst));
    drop(occupied);
    assert_eq!(runtime.block_on(job).unwrap(), Some(vec![1, 2, 3]));
    assert!(polled.load(Ordering::SeqCst));
}

#[test]
fn preview_jobs_capture_runtime_before_gpui_polls_future() {
    let _saturating = SATURATING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let runtime = runtime();
    let job = {
        let _entered = runtime.enter();
        load(|| Ok::<_, String>(42))
    };
    // Asset futures may be polled on a GPUI worker outside Tokio's context.
    assert!(Handle::try_current().is_err());
    assert_eq!(futures::executor::block_on(job).unwrap(), 42);
}

#[test]
fn preview_jobs_missing_runtime_returns_error_without_calling_decoder() {
    assert!(Handle::try_current().is_err());
    let result = futures::executor::block_on(load(|| -> Result<(), String> {
        panic!("A missing runtime must not invoke the decoder");
    }));
    assert!(result.unwrap_err().contains("Preview runtime unavailable"));
}
#[test]
fn preview_jobs_cancel_after_admission_before_blocking_worker_starts() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let queue = PreviewQueue::new(1);
    let blocker = Blocker::default();
    let _release = ReleaseOnDrop(blocker.clone());
    let work_blocker = blocker.clone();
    let (started, received) = mpsc::channel();
    let occupied_worker = runtime.spawn_blocking(move || {
        started.send(()).unwrap();
        work_blocker.wait();
    });
    received.recv_timeout(PATIENCE).unwrap();
    let cancellation = Cancellation::default();
    let called = Arc::new(AtomicBool::new(false));
    let worker_called = called.clone();
    let mut job = Box::pin(queue.run(
        runtime.handle().clone(),
        Some(cancellation.clone()),
        move || {
            worker_called.store(true, Ordering::SeqCst);
            Ok::<_, String>(())
        },
    ));
    assert!(poll_once(job.as_mut()).is_pending());
    assert_eq!(queue.slots.available_permits(), 0);
    cancellation.cancel();
    blocker.release();
    assert_eq!(runtime.block_on(job).unwrap(), None);
    runtime.block_on(occupied_worker).unwrap();
    assert!(!called.load(Ordering::SeqCst));
    assert_eq!(queue.slots.available_permits(), 1);
}

#[test]
fn preview_jobs_active_video_does_not_occupy_still_admission() {
    let _saturating = SATURATING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let runtime = runtime();
    let blocker = Blocker::default();
    let _release = ReleaseOnDrop(blocker.clone());
    let work_blocker = blocker.clone();
    let (started, received) = mpsc::channel();
    let cancellation = Cancellation::default();
    let (video, still) = {
        let _entered = runtime.enter();
        (
            load_video(cancellation, move || {
                started.send(()).unwrap();
                work_blocker.wait();
                Ok::<_, String>(())
            }),
            load(|| Ok::<_, String>(8)),
        )
    };
    let mut video = Box::pin(video);
    assert!(poll_once(video.as_mut()).is_pending());
    received.recv_timeout(PATIENCE).unwrap();
    assert_eq!(
        runtime
            .block_on(async { tokio::time::timeout(PATIENCE, still).await.unwrap() })
            .unwrap(),
        8
    );
    blocker.release();
    assert_eq!(runtime.block_on(video).unwrap(), Some(()));
}

#[test]
fn preview_jobs_stuck_hover_read_gives_its_slot_back_within_the_spare_limit() {
    let runtime = runtime();
    let queue = PreviewQueue::new(1);
    let spares = Arc::new(Semaphore::new(1));
    let blocker = Blocker::default();
    let _release = ReleaseOnDrop(blocker.clone());
    // The second read has its own blocker: releasing it first keeps the
    // first read's spare taken until the second read has returned.
    let second_blocker = Blocker::default();
    let _release_second = ReleaseOnDrop(second_blocker.clone());
    let deadline = Duration::from_millis(50);
    let stuck = |blocker: Blocker| {
        move || {
            blocker.wait();
            Ok::<_, String>(5)
        }
    };
    // Past the deadline the first read reports a timeout and frees the slot.
    let first = runtime.block_on(async {
        tokio::time::timeout(
            PATIENCE,
            queue.run_with_deadline(
                runtime.handle().clone(),
                deadline,
                &spares,
                stuck(blocker.clone()),
            ),
        )
        .await
    });
    assert!(first
        .unwrap()
        .unwrap_err()
        .starts_with("PreviewWorkerTimeout:"));
    assert_eq!(queue.slots.available_permits(), 1);
    assert_eq!(spares.available_permits(), 0);
    // Without a spare left, the next stuck read keeps its slot until it returns.
    let mut second = Box::pin(queue.run_with_deadline(
        runtime.handle().clone(),
        deadline,
        &spares,
        stuck(second_blocker.clone()),
    ));
    let waiting = runtime.block_on(async {
        tokio::time::timeout(Duration::from_millis(300), second.as_mut()).await
    });
    assert!(waiting.is_err());
    assert_eq!(queue.slots.available_permits(), 0);
    second_blocker.release();
    let second = runtime.block_on(async { tokio::time::timeout(PATIENCE, second).await });
    assert_eq!(second.unwrap().unwrap(), 5);
    // The first read returns its spare once its thread ends.
    blocker.release();
    let started = std::time::Instant::now();
    while spares.available_permits() == 0 {
        assert!(started.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(queue.slots.available_permits(), 1);
}

#[test]
fn preview_jobs_stuck_hover_read_gives_its_slot_back_after_its_caller_left() {
    let runtime = runtime();
    let queue = PreviewQueue::new(1);
    let spares = Arc::new(Semaphore::new(1));
    let blocker = Blocker::default();
    let _release = ReleaseOnDrop(blocker.clone());
    let work_blocker = blocker.clone();
    let (started, received) = mpsc::channel();
    let mut closed = Box::pin(queue.run_with_deadline(
        runtime.handle().clone(),
        Duration::from_millis(50),
        &spares,
        move || {
            started.send(()).unwrap();
            work_blocker.wait();
            Ok::<_, String>(1)
        },
    ));
    assert!(poll_once(closed.as_mut()).is_pending());
    received.recv_timeout(PATIENCE).unwrap();
    // The pointer leaves: the tooltip drops its load before the deadline.
    drop(closed);
    let next = runtime.block_on(async {
        tokio::time::timeout(
            PATIENCE,
            queue.run_with_deadline(runtime.handle().clone(), PATIENCE, &spares, || {
                Ok::<_, String>(2)
            }),
        )
        .await
    });
    assert_eq!(next.unwrap().unwrap(), 2);
    assert_eq!(spares.available_permits(), 0);
    blocker.release();
    let started = std::time::Instant::now();
    while spares.available_permits() == 0 {
        assert!(started.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(queue.slots.available_permits(), 1);
}

#[test]
fn preview_jobs_hover_deadline_runs_when_polled_outside_tokio() {
    let runtime = runtime();
    let queue = PreviewQueue::new(1);
    let spares = Arc::new(Semaphore::new(1));
    let blocker = Blocker::default();
    let _release = ReleaseOnDrop(blocker.clone());
    let work_blocker = blocker.clone();
    // GPUI polls hover futures on its own threads, without a Tokio context.
    assert!(Handle::try_current().is_err());
    let quick = futures::executor::block_on(queue.run_with_deadline(
        runtime.handle().clone(),
        Duration::from_millis(50),
        &spares,
        || Ok::<_, String>(3),
    ));
    assert_eq!(quick.unwrap(), 3);
    let stuck = futures::executor::block_on(queue.run_with_deadline(
        runtime.handle().clone(),
        Duration::from_millis(50),
        &spares,
        move || {
            work_blocker.wait();
            Ok::<_, String>(4)
        },
    ));
    assert!(stuck.unwrap_err().starts_with("PreviewWorkerTimeout:"));
}
