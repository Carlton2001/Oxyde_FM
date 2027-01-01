use super::*;

fn job(kind: Kind, name: &'static str, ran: &Arc<Mutex<Vec<&'static str>>>) -> Job {
    let ran = ran.clone();
    Job {
        kind,
        run: Box::new(move || lock(&ran).push(name)),
    }
}

fn due(after: Duration) -> Kind {
    Kind::Prefetch {
        due: Instant::now() + after,
    }
}

fn run_all(worker: &Worker) {
    while let Ok(job) = worker.take() {
        (job.run)();
    }
}

#[test]
fn requests_go_first_and_only_the_latest_prefetch_is_read() {
    let worker = new_worker().unwrap();
    let ran = Arc::new(Mutex::new(Vec::new()));
    worker.push(job(due(Duration::ZERO), "first prefetch", &ran));
    worker.push(job(Kind::Request, "request", &ran));
    worker.push(job(due(Duration::ZERO), "second prefetch", &ran));
    worker.push(job(Kind::Request, "later request", &ran));
    run_all(&worker);
    assert_eq!(*lock(&ran), ["request", "later request", "second prefetch"]);
    assert!(matches!(worker.take(), Err(None)));
}

#[test]
fn a_prefetch_waits_for_its_delay_but_not_a_request() {
    let worker = new_worker().unwrap();
    let ran = Arc::new(Mutex::new(Vec::new()));
    worker.push(job(due(Duration::from_secs(5)), "prefetch", &ran));
    assert!(!worker.has_due_job());
    let Err(Some(wait)) = worker.take() else {
        panic!("a prefetch not due yet runs");
    };
    assert!(wait <= Duration::from_secs(5) && wait > Duration::from_secs(4));
    worker.push(job(Kind::Request, "request", &ran));
    assert!(worker.has_due_job());
    run_all(&worker);
    assert_eq!(*lock(&ran), ["request"]);
}

#[test]
fn a_thread_is_stuck_only_once_one_job_ran_long_enough() {
    let worker = new_worker().unwrap();
    let limit = STUCK_AFTER.as_millis() as u64;
    assert!(!worker.stuck_at(limit * 10));
    worker.busy_since.store(100, Ordering::Release);
    assert!(!worker.stuck_at(100 + limit - 1));
    assert!(worker.stuck_at(100 + limit));
    worker.busy(|| assert!(!worker.stuck_at(now_ms())));
    assert_eq!(worker.busy_since.load(Ordering::Acquire), 0);
}

#[test]
fn requests_run_in_turn_on_one_thread_that_owns_a_window() {
    let answer = || (std::thread::current().id(), !owner_window().is_invalid());
    let (first_thread, has_window) = call(answer).unwrap();
    assert!(has_window);
    assert_ne!(first_thread, std::thread::current().id());
    let (second_thread, _) = call(answer).unwrap();
    assert_eq!(first_thread, second_thread);
}

/// The clock of a wait long enough for a job to be stuck.
fn later() -> u64 {
    now_ms() + STUCK_AFTER.as_millis() as u64
}

#[test]
fn a_command_behind_a_stuck_extension_fails_and_never_runs() {
    let worker = Arc::new(new_worker().unwrap());
    worker.busy_since.store(now_ms(), Ordering::Release);
    let ran = Arc::new(AtomicBool::new(false));
    let job = ran.clone();
    let result = run_alone(&worker, move || job.store(true, Ordering::Release), later);
    assert!(result.is_err());
    assert!(worker.take().is_err() && !ran.load(Ordering::Acquire));
}

#[test]
fn a_command_that_started_is_awaited_however_long_it_takes() {
    let worker = Arc::new(new_worker().unwrap());
    let thread = worker.clone();
    let running = std::thread::spawn(move || loop {
        if let Ok(job) = thread.take() {
            return thread.busy(job.run);
        }
        std::thread::yield_now();
    });
    let job = || std::thread::sleep(Duration::from_millis(500));
    assert!(run_alone(&worker, job, later).is_ok());
    running.join().unwrap();
}
