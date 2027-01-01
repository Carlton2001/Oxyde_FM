use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn mixed_workers_wait_for_memory_even_when_a_process_slot_is_free() {
    let budget = Budget::new(2048, 4);
    let first = budget.acquire(1024, &|| Ok(()), Duration::ZERO).unwrap();
    let second = budget.acquire(512, &|| Ok(()), Duration::ZERO).unwrap();
    assert_eq!(
        budget
            .acquire(1024, &|| Ok(()), Duration::ZERO)
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::WouldBlock
    );
    drop(second);
    let third = budget.acquire(1024, &|| Ok(()), Duration::ZERO).unwrap();
    assert_eq!(budget.usage.lock().unwrap().bytes, 2048);
    drop((first, third));
    assert_eq!(budget.usage.lock().unwrap().bytes, 0);
}

#[test]
fn large_workers_leave_an_envelope_and_process_slot_for_navigation() {
    let budget = Budget::with_reserve(2560, 4, 512, 0);
    let bulk = budget.acquire(1024, &|| Ok(()), Duration::ZERO).unwrap();
    let targeted = budget.acquire(1024, &|| Ok(()), Duration::ZERO).unwrap();
    assert!(budget.acquire(1024, &|| Ok(()), Duration::ZERO).is_err());
    let navigation = budget.acquire(512, &|| Ok(()), Duration::ZERO).unwrap();
    assert_eq!(budget.usage.lock().unwrap().bytes, 2560);
    drop((bulk, targeted, navigation));
    let budget = Budget::with_reserve(4096, 4, 512, 0);
    let jobs = (0..3)
        .map(|_| budget.acquire(600, &|| Ok(()), Duration::ZERO).unwrap())
        .collect::<Vec<_>>();
    assert!(budget.acquire(600, &|| Ok(()), Duration::ZERO).is_err());
    assert!(budget.acquire(512, &|| Ok(()), Duration::ZERO).is_ok());
    drop(jobs);
}

#[test]
fn seven_encoder_reservation_preserves_navigation_without_admitting_a_second_bulk_job() {
    let budget = Budget::with_reserve(MEMORY_BYTES, MAX_WORKERS, INTERACTIVE_RESERVE, 0);
    let encoder = budget
        .acquire(2 * 1024 * 1024 * 1024, &|| Ok(()), Duration::ZERO)
        .unwrap();
    assert!(budget
        .acquire(1024 * 1024 * 1024, &|| Ok(()), Duration::ZERO)
        .is_err());
    let navigation = budget
        .acquire(INTERACTIVE_RESERVE, &|| Ok(()), Duration::ZERO)
        .unwrap();
    assert_eq!(budget.usage.lock().unwrap().bytes, MEMORY_BYTES);
    drop((encoder, navigation));
    assert_eq!(budget.usage.lock().unwrap().bytes, 0);
}

#[test]
fn an_encoder_with_its_own_pool_takes_neither_memory_nor_the_last_process_from_the_others() {
    let large = 1024 * 1024 * 1024;
    let budget = Budget::with_reserve(MEMORY_BYTES, 3, INTERACTIVE_RESERVE, 6 * large);
    let encoder = |bytes| budget.acquire_in(Pool::Encoder, bytes, &|| Ok(()), Duration::ZERO);
    let first = encoder(6 * large).unwrap();
    assert!(
        encoder(1).is_err(),
        "one encoder's memory is never lent twice"
    );
    let decoder = budget.acquire(large, &|| Ok(()), Duration::ZERO).unwrap();
    assert!(budget.acquire(large, &|| Ok(()), Duration::ZERO).is_err());
    let navigation = budget
        .acquire(INTERACTIVE_RESERVE, &|| Ok(()), Duration::ZERO)
        .unwrap();
    drop((first, decoder, navigation));
    let usage = budget.usage.lock().unwrap();
    assert_eq!((usage.bytes, usage.encoder_bytes), (0, 0));
    assert_eq!((usage.workers, usage.large_workers), (0, 0));
}

#[test]
fn encoder_memory_follows_the_computer_within_its_bounds() {
    let grant = |ordinary, total, available| {
        encoder_grant(ordinary, encoder_ceiling(total), total, available)
    };
    // 4 GiB: two LZMA2 threads instead of four or more.
    assert_eq!(grant(2 * GIB, 4 * GIB, 2 * GIB), GIB);
    // 8 GiB, whatever is free: as ever, and in the common pool.
    assert_eq!(encoder_ceiling(8 * GIB), 0);
    assert_eq!(grant(2 * GIB, 8 * GIB, 7 * GIB), 2 * GIB);
    assert_eq!(grant(GIB, 8 * GIB, GIB / 2), GIB);
    // 16 GiB, less what the hardware keeps.
    assert_eq!(grant(GIB, 16 * GIB - GIB / 2, 8 * GIB), 2 * GIB);
    assert_eq!(grant(GIB, 32 * GIB, 20 * GIB), 4 * GIB);
    assert_eq!(grant(2 * GIB, 64 * GIB, 40 * GIB), 6 * GIB);
    assert_eq!(grant(2 * GIB, 1024 * GIB, 900 * GIB), MAX_ENCODE_MEMORY);
    // A large computer whose memory is in use.
    assert_eq!(grant(2 * GIB, 64 * GIB, 6 * GIB), 3 * GIB);
    assert_eq!(grant(2 * GIB, 64 * GIB, GIB), 2 * GIB);
}

#[test]
fn cancelled_wait_and_failed_preparation_return_to_a_usable_budget() {
    let budget = Budget::new(1024, 1);
    let permit = budget.acquire(512, &|| Ok(()), Duration::ZERO).unwrap();
    let calls = AtomicUsize::new(0);
    let error = budget
        .acquire(
            512,
            &|| {
                if calls.fetch_add(1, Ordering::SeqCst) > 1 {
                    Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"))
                } else {
                    Ok(())
                }
            },
            Duration::from_secs(1),
        )
        .err()
        .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    drop(permit);
    let result = (|| -> io::Result<()> {
        let _permit = budget.acquire(1024, &|| Ok(()), Duration::ZERO)?;
        Err(io::Error::other("preparation failed"))
    })();
    assert!(result.is_err());
    assert!(budget.acquire(1024, &|| Ok(()), Duration::ZERO).is_ok());
}

#[test]
fn concurrent_mixed_envelopes_never_exceed_the_common_limits() {
    let budget = Budget::new(2048, 4);
    let peak = Arc::new(AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for index in 0..24 {
            let budget = budget.clone();
            let peak = peak.clone();
            scope.spawn(move || {
                let permit = budget
                    .acquire(
                        if index % 3 == 0 { 1024 } else { 512 },
                        &|| Ok(()),
                        Duration::from_secs(5),
                    )
                    .unwrap();
                {
                    let usage = budget.usage.lock().unwrap();
                    assert!(usage.bytes <= 2048 && usage.workers <= 4);
                    peak.fetch_max(usage.bytes, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_millis(5));
                drop(permit);
            });
        }
    });
    let usage = budget.usage.lock().unwrap();
    assert_eq!((usage.bytes, usage.workers), (0, 0));
    assert!(peak.load(Ordering::SeqCst) >= 1024);
}

#[test]
fn shared_job_has_native_aggregate_limits_without_breakaway() {
    let encoder = 2 * GIB as usize;
    let grid = 3 * GIB as usize;
    let jobs = create_jobs(encoder, grid).unwrap();
    for (job, bytes, workers) in [
        (
            &jobs.root,
            MEMORY_BYTES + encoder + grid,
            MAX_WORKERS + GRID_WORKERS,
        ),
        (jobs.grid.as_ref().unwrap(), grid, GRID_WORKERS),
        // An encoder's share stays closed to the workers that parse files.
        (&jobs.common, MEMORY_BYTES, MAX_WORKERS),
    ] {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        unsafe {
            QueryInformationJobObject(
                Some(HANDLE(job.as_raw_handle())),
                JobObjectExtendedLimitInformation,
                (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
                None,
            )
        }
        .unwrap();
        assert_eq!(info.JobMemoryLimit, bytes);
        assert_eq!(
            info.BasicLimitInformation.ActiveProcessLimit,
            workers as u32
        );
        assert_eq!(
            (info.BasicLimitInformation.LimitFlags
                & (JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK))
                .0,
            0
        );
    }
    let mut cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION::default();
    unsafe {
        QueryInformationJobObject(
            Some(HANDLE(jobs.root.as_raw_handle())),
            JobObjectCpuRateControlInformation,
            (&mut cpu as *mut JOBOBJECT_CPU_RATE_CONTROL_INFORMATION).cast(),
            std::mem::size_of_val(&cpu) as u32,
            None,
        )
    }
    .unwrap();
    assert_eq!(unsafe { cpu.Anonymous.CpuRate }, 7000);
    assert_eq!(
        cpu.ControlFlags,
        JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP
    );
}

/// The process probed by each pool, once in its jobs.
#[test]
fn only_an_encoder_reaches_past_the_common_total() {
    use std::io::{BufRead, Write};
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const MIB: usize = 1024 * 1024;
    let root = create_job_with_limits(256 * MIB, 4).unwrap();
    limit_processor(&root).unwrap();
    let jobs = Jobs {
        root,
        common: create_job_with_limits(64 * MIB, 4).unwrap(),
        grid: Some(create_job_with_limits(64 * MIB, 4).unwrap()),
    };
    for (pool, expected) in [
        (Pool::Common, false),
        (Pool::Encoder, true),
        (Pool::Grid, false),
        (Pool::Common, false),
    ] {
        let own = super::super::windows_preview_worker::job(200 * MIB).unwrap();
        let mut command =
            super::super::windows_process_launch::native_probe::command("memory-bytes");
        command
            .arg((128 * MIB).to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x08000000);
        let mut child = super::super::windows_process_launch::spawn(command).unwrap();
        jobs.attach(pool, HANDLE(child.as_raw_handle())).unwrap();
        unsafe {
            AssignProcessToJobObject(HANDLE(own.as_raw_handle()), HANDLE(child.as_raw_handle()))
        }
        .unwrap();
        child.stdin.as_mut().unwrap().write_all(&[0xA7]).unwrap();
        let mut report = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut report)
            .unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(report.trim(), format!("allocation={expected}"), "{pool:?}");
    }
}

#[test]
fn native_aggregate_job_refuses_combined_allocations_that_fit_each_individual_job() {
    use std::io::{BufRead, Write};
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    let root = create_job_with_limits(64 * 1024 * 1024, 4).unwrap();
    let mut children = Vec::new();
    let mut jobs = Vec::new();
    for expected in [true, false] {
        let job = super::super::windows_preview_worker::job(128 * 1024 * 1024).unwrap();
        let mut command =
            super::super::windows_process_launch::native_probe::command("memory-bytes");
        command
            .arg((48 * 1024 * 1024).to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x08000000);
        let mut child = super::super::windows_process_launch::spawn(command).unwrap();
        unsafe {
            AssignProcessToJobObject(HANDLE(root.as_raw_handle()), HANDLE(child.as_raw_handle()))
                .unwrap();
            AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle()))
                .unwrap();
        }
        child.stdin.as_mut().unwrap().write_all(&[0xA7]).unwrap();
        let mut report = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut report)
            .unwrap();
        children.push(child);
        jobs.push(job);
        assert_eq!(report.trim(), format!("allocation={expected}"));
    }
    for child in &mut children {
        let _ = child.kill();
        let _ = child.wait();
    }
    drop(jobs);
}

#[test]
fn delayed_exit_retains_admission_until_native_exit_is_confirmed() {
    use std::os::windows::process::CommandExt;
    let budget = Budget::new(1024, 1);
    let permit = budget.acquire(512, &|| Ok(()), Duration::ZERO).unwrap();
    let mut command = super::super::windows_process_launch::native_probe::command("hold-no-gate");
    command.creation_flags(0x08000000);
    let mut child = super::super::windows_process_launch::spawn(command).unwrap();
    let cleaned = Arc::new(AtomicUsize::new(0));
    let cleanup_witness = cleaned.clone();
    retain_until_exit(HANDLE(child.as_raw_handle()), permit, move || {
        cleanup_witness.store(1, Ordering::SeqCst);
    });
    assert!(budget.acquire(512, &|| Ok(()), Duration::ZERO).is_err());
    assert_eq!(cleaned.load(Ordering::SeqCst), 0);
    child.kill().unwrap();
    child.wait().unwrap();
    let replacement = budget
        .acquire(1024, &|| Ok(()), Duration::from_secs(3))
        .unwrap();
    drop(replacement);
    assert_eq!(cleaned.load(Ordering::SeqCst), 1);
    assert_eq!(budget.usage.lock().unwrap().workers, 0);
}

#[test]
fn thumbnail_sessions_follow_the_computer_within_their_bounds() {
    // Two cores, or a 4 GiB computer: nothing beyond what it had.
    assert_eq!(thumbnail_sessions_for(8 * GIB, 2), 1);
    assert_eq!(thumbnail_sessions_for(4 * GIB, 16), 1);
    assert_eq!(grid_ceiling(8 * GIB, 2), 0);
    assert_eq!(thumbnail_sessions_for(8 * GIB, 16), 2);
    // 16 GiB, less what the hardware keeps.
    let sixteen = 16 * GIB - GIB / 2;
    assert_eq!(thumbnail_sessions_for(sixteen, 4), 2);
    assert_eq!(thumbnail_sessions_for(sixteen, 16), 3);
    assert_eq!(grid_ceiling(sixteen, 3), 5 * GIB as usize / 2);
    assert_eq!(thumbnail_sessions_for(32 * GIB, 32), MAX_THUMBNAIL_SESSIONS);
    assert_eq!(
        thumbnail_sessions_for(1024 * GIB, 256),
        MAX_THUMBNAIL_SESSIONS
    );
}

#[test]
fn a_waiting_worker_is_served_by_a_borrowed_session_and_stops_new_ones() {
    let budget = Budget::with_reserve(MEMORY_BYTES, MAX_WORKERS, INTERACTIVE_RESERVE, 0);
    let borrowed = budget.borrow(THUMBNAIL_SESSION_BYTES).unwrap();
    let icons = budget
        .acquire(THUMBNAIL_SESSION_BYTES, &|| Ok(()), Duration::ZERO)
        .unwrap();
    let document = budget
        .acquire(GIB as usize, &|| Ok(()), Duration::ZERO)
        .unwrap();
    let waiter = budget.clone();
    let viewer = std::thread::spawn(move || {
        waiter.acquire(GIB as usize, &|| Ok(()), Duration::from_secs(60))
    });
    while budget.waiting.load(Ordering::SeqCst) == 0 {
        std::thread::yield_now();
    }
    // What a borrowed session does once `must_yield` tells it.
    drop(borrowed);
    let viewer = viewer.join().unwrap().unwrap();
    assert_eq!(budget.waiting.load(Ordering::SeqCst), 0);
    drop((viewer, icons, document));
    let _waiting = Waiting::new(&budget);
    assert_eq!(
        budget.borrow(ICON_SESSION_BYTES).err().unwrap().kind(),
        io::ErrorKind::ResourceBusy
    );
}

#[test]
fn a_rested_session_gives_its_room_to_a_waiting_worker() {
    // The Viewer on an image, a folder of PDFs and its icons, then an extraction.
    let budget = Budget::with_reserve(MEMORY_BYTES, MAX_WORKERS, INTERACTIVE_RESERVE, 0);
    let acquire = |bytes| budget.acquire(bytes, &|| Ok(()), Duration::ZERO).unwrap();
    let viewer = acquire(GIB as usize);
    let sessions = [512 * 1024 * 1024, ICON_SESSION_BYTES].map(acquire);
    assert!(!budget.rested_must_yield(RESTED));
    let waiter = budget.clone();
    let extraction = std::thread::spawn(move || {
        waiter.acquire(GIB as usize, &|| Ok(()), Duration::from_secs(60))
    });
    while budget.waiting.load(Ordering::SeqCst) == 0 {
        std::thread::yield_now();
    }
    assert!(
        !budget.rested_must_yield(RESTED / 2),
        "a session in use stays"
    );
    assert!(budget.rested_must_yield(RESTED));
    drop(viewer);
    drop((extraction.join().unwrap().unwrap(), sessions));
    assert!(!budget.rested_must_yield(RESTED));
}

#[test]
fn a_borrowed_session_never_waits_and_leaves_room_for_a_document_and_a_video() {
    let budget = Budget::with_reserve(MEMORY_BYTES, MAX_WORKERS, INTERACTIVE_RESERVE, 0);
    let hover = budget
        .acquire(THUMBNAIL_SESSION_BYTES, &|| Ok(()), Duration::ZERO)
        .unwrap();
    let thumbnails = budget.borrow(THUMBNAIL_SESSION_BYTES).unwrap();
    let icons = budget.borrow(ICON_SESSION_BYTES).unwrap();
    let refused = budget.borrow(THUMBNAIL_SESSION_BYTES).err().unwrap();
    assert_eq!(refused.kind(), io::ErrorKind::ResourceBusy);
    let document = budget
        .acquire(THUMBNAIL_SESSION_BYTES, &|| Ok(()), Duration::ZERO)
        .unwrap();
    let video = budget
        .acquire(THUMBNAIL_SESSION_BYTES, &|| Ok(()), Duration::ZERO)
        .unwrap();
    drop((hover, thumbnails, icons, document, video));
    let usage = budget.usage.lock().unwrap();
    assert_eq!((usage.bytes, usage.workers), (0, 0));
}
