use super::*;
use std::sync::atomic::AtomicUsize;

fn file(name: &str) -> ContentFile {
    ContentFile {
        path: name.into(),
        link: false,
        on_root_volume: true,
    }
}

fn collect(pool: &ContentPool, count: usize) -> Vec<(usize, Matched)> {
    let mut answers = Vec::new();
    while answers.len() < count {
        answers.extend(pool.answer(true));
    }
    answers.sort_by_key(|(index, _)| *index);
    answers
}

#[test]
fn every_job_is_answered_once_with_its_own_result() {
    let running = AtomicUsize::new(0);
    let most = AtomicUsize::new(0);
    let matches = |file: &ContentFile| {
        most.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        std::thread::yield_now();
        running.fetch_sub(1, Ordering::SeqCst);
        match file.path.to_str().unwrap().parse::<usize>().unwrap() % 3 {
            0 => Err(io::Error::other("unreadable")),
            rest => Ok(rest == 1),
        }
    };
    let answers = with_content_pool(4, &AtomicBool::new(false), &matches, |pool| {
        for index in 0..200 {
            pool.submit(index, file(&index.to_string()));
        }
        collect(pool, 200)
    });
    for (expected, (index, matched)) in answers.into_iter().enumerate() {
        assert_eq!(index, expected);
        assert_eq!(matched.ok(), [None, Some(true), Some(false)][index % 3]);
    }
    assert!(most.load(Ordering::SeqCst) <= 4);
}

#[test]
fn ending_the_search_stops_reads_and_drops_the_queue() {
    let finished = AtomicBool::new(false);
    let started = AtomicUsize::new(0);
    let matches = |_: &ContentFile| {
        started.fetch_add(1, Ordering::SeqCst);
        // A read that never ends by itself.
        while !finished.load(Ordering::Relaxed) {
            std::thread::yield_now();
        }
        Ok(false)
    };
    with_content_pool(2, &finished, &matches, |pool| {
        for index in 0..100 {
            pool.submit(index, file("a"));
        }
        while started.load(Ordering::SeqCst) < 2 {
            std::thread::yield_now();
        }
    });
    assert_eq!(started.load(Ordering::SeqCst), 2);
}

#[test]
fn a_panic_while_reading_ends_the_search() {
    let finished = AtomicBool::new(false);
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_content_pool(2, &finished, &|_| panic!("reader"), |pool| {
            pool.submit(0, file("a"));
            collect(pool, 1).len()
        })
    }));
    assert!(result.is_err());
}
