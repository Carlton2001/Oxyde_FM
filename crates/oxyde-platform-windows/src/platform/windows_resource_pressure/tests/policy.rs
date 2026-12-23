use super::*;
#[test]
fn measured_thresholds_refuse_each_exhausted_resource_and_accept_recovery() {
    let healthy = Sample {
        parent_commit: PARENT_COMMIT - 1,
        parent_handles: PARENT_HANDLES - 1,
        kept_handles: 0,
        available_physical: MIN_AVAILABLE,
        total_physical: 16 * 1024 * 1024 * 1024,
        available_commit: MIN_AVAILABLE,
    };
    assert!(healthy.admitted());
    for pressured in [
        Sample {
            parent_commit: PARENT_COMMIT,
            ..healthy
        },
        Sample {
            parent_handles: PARENT_HANDLES,
            ..healthy
        },
        Sample {
            available_physical: MIN_AVAILABLE - 1,
            ..healthy
        },
        Sample {
            available_commit: MIN_AVAILABLE - 1,
            ..healthy
        },
    ] {
        assert!(!pressured.admitted());
        assert!(healthy.admitted());
    }
}
#[test]
fn handles_kept_for_archives_neither_trip_nor_hide_the_leak_guard() {
    let kept = kept_handles::CEILING;
    let extracting = Sample {
        parent_commit: 0,
        parent_handles: kept as u32 + PARENT_HANDLES - 1,
        kept_handles: kept,
        available_physical: MIN_AVAILABLE,
        total_physical: 16 * 1024 * 1024 * 1024,
        available_commit: MIN_AVAILABLE,
    };
    assert!(extracting.admitted());
    // One more handle than the operations account for is a leak like any other.
    assert!(!Sample {
        parent_handles: extracting.parent_handles + 1,
        ..extracting
    }
    .admitted());
    assert!(!Sample {
        kept_handles: kept - 1,
        ..extracting
    }
    .admitted());
}
#[test]
fn native_measurements_return_real_parent_and_system_counters() {
    let sample = Sample::read().unwrap();
    assert!(sample.parent_commit > 0);
    assert!(sample.parent_handles > 0);
    assert!(sample.available_physical > 0 && sample.available_commit > 0);
}

#[test]
fn native_worker_handle_saturation_stops_work_and_allows_a_subsequent_worker() {
    use super::super::{windows_preview_worker, windows_process_launch::native_probe};
    let error = windows_preview_worker::supervise(
        native_probe::command("handles"),
        Duration::from_secs(15),
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
    assert!(error.to_string().contains("Worker handle pressure"));
    let reply = windows_preview_worker::supervise(
        native_probe::command("success"),
        Duration::from_secs(15),
    )
    .unwrap();
    assert_eq!(reply, [1]);
}

#[test]
fn a_small_machine_needs_a_smaller_physical_floor() {
    let small = Sample {
        parent_commit: 0,
        parent_handles: 0,
        kept_handles: 0,
        available_physical: 300 * 1024 * 1024,
        total_physical: 4 * 1024 * 1024 * 1024,
        available_commit: MIN_AVAILABLE,
    };
    assert!(small.admitted());
    assert!(!Sample {
        available_physical: 200 * 1024 * 1024,
        ..small
    }
    .admitted());
}
