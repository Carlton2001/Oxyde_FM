use super::*;
use oxyde_archive_protocol::utils::archive_io_protocol::MIN_ENCODE_MEMORY;

#[test]
fn zip_jobs_preserve_order_content_and_requested_level() {
    let mut jobs = ZipJobs::new(MIN_ENCODE_MEMORY);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let bytes = vec![b'x'; MIB];
    for id in 0..3 {
        jobs.push(
            empty_entry(id, format!("file-{id}"), false, bytes.len() as u64),
            bytes.clone(),
            6,
        )
        .unwrap();
    }
    jobs.drain(&mut writer, &|| Ok(())).unwrap();
    let mut archive = zip::ZipArchive::new(writer.finish().unwrap()).unwrap();
    assert_eq!(archive.len(), 3);
    for id in 0..3 {
        let mut file = archive.by_index(id).unwrap();
        assert_eq!(file.name().unwrap(), format!("file-{id}"));
        let mut decoded = Vec::new();
        file.read_to_end(&mut decoded).unwrap();
        assert_eq!(decoded, bytes);
        assert!(
            file.compressed_size() < 2000,
            "level 6 must not be replaced by level 1"
        );
    }
}

#[test]
fn small_members_reuse_encoder_threads_within_admission() {
    let mut jobs = ZipJobs::new(MIN_ENCODE_MEMORY);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for id in 0..50 {
        while jobs.full(10, 2) {
            jobs.drain_one(&mut writer, &|| Ok(())).unwrap();
        }
        jobs.push(
            empty_entry(id, format!("f{id}"), false, 10),
            vec![b'a'; 10],
            6,
        )
        .unwrap();
    }
    jobs.drain(&mut writer, &|| Ok(())).unwrap();
    assert!(jobs.pool.workers.len() <= 2);
    assert_eq!(
        zip::ZipArchive::new(writer.finish().unwrap())
            .unwrap()
            .len(),
        50
    );
}

#[test]
fn admission_bounds_jobs_and_buffers_and_propagates_cancellation() {
    let mut jobs = ZipJobs::new(MIN_ENCODE_MEMORY);
    jobs.push(empty_entry(0, "a".into(), false, 0), Vec::new(), 1)
        .unwrap();
    assert!(jobs.full(1, 1));
    assert!(jobs.full(256 * MIB as u64, 16));
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let error = jobs
        .drain(&mut writer, &|| {
            Err(io::Error::new(io::ErrorKind::Interrupted, "cancel"))
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}

#[test]
fn buffered_solid_reads_still_checkpoint() {
    let cancelled = std::cell::Cell::new(false);
    let mut reader = Checked {
        reader: Cursor::new(vec![0; MAX_BLOCK * 2]),
        checkpoint: &|| match cancelled.get() {
            true => Err(io::Error::new(io::ErrorKind::Interrupted, "cancel")),
            false => Ok(()),
        },
    };
    reader.read_exact(&mut vec![0; MAX_BLOCK]).unwrap();
    cancelled.set(true);
    assert_eq!(
        reader.read(&mut [0]).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn seven_plans_fit_the_memory_granted_and_never_change_how_blocks_are_cut() {
    const GIB: u64 = 1024 * MIB as u64;
    let plan = |level, threads, memory| {
        let plan = SevenPlan::new(level, threads, memory);
        (plan.threads, plan.blocks)
    };
    // An ordinary computer.
    assert_eq!(plan(1, 16, 2 * GIB), (16, 1));
    assert_eq!(plan(6, 16, 2 * GIB), (6, 1));
    assert_eq!(plan(9, 16, 2 * GIB), (3, 1));
    // With memory to spare, several solid blocks at once.
    assert_eq!(plan(6, 16, 6 * GIB), (16, 4));
    assert_eq!(plan(9, 16, 6 * GIB), (11, 4));
    // A small one, and Turbo off.
    assert_eq!(plan(6, 4, GIB), (2, 1));
    assert_eq!(plan(9, 4, GIB), (1, 1));
    for level in [1, 6, 9] {
        assert_eq!(plan(level, 1, 6 * GIB), (1, 1));
        for threads in 1..=16 {
            for memory in 2..=6 {
                let plan = SevenPlan::new(level, threads, memory * GIB);
                let used = plan.threads.min(SOLID_BUFFER as usize / plan.chunk());
                assert!(plan.blocks * used <= threads);
                assert!(
                    (plan.blocks * (used * (plan.dictionary * 12 + 32 * MIB))
                        + (plan.blocks - 1) * 2 * SOLID_BUFFER as usize) as u64
                        <= encoder_memory(memory * GIB)
                );
                assert_eq!(plan.chunk(), SevenPlan::new(level, 1, GIB).chunk());
            }
        }
    }
}

#[test]
fn solid_blocks_stop_waiting_and_encoding_once_cancelled() {
    let mut jobs = SolidJobs::new();
    let plan = SevenPlan::new(1, 1, MIN_ENCODE_MEMORY);
    let solid = |name: &str| {
        vec![(
            sevenz_rust2::ArchiveEntry::new_file(name),
            vec![b'x'; 16 * MIB],
        )]
    };
    for name in ["a", "b"] {
        jobs.push(vec![plan.options(MIB as u64).into()], solid(name))
            .unwrap();
    }
    let mut writer = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
    let error = jobs
        .drain_to(0, &mut writer, &|| {
            Err(io::Error::new(io::ErrorKind::Interrupted, "cancel"))
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    let mut abandoned = Wanted {
        reader: Cursor::new(vec![0; 10]),
        abandoned: Arc::new(AtomicBool::new(true)),
    };
    assert!(abandoned.read(&mut [0]).is_err());
}
