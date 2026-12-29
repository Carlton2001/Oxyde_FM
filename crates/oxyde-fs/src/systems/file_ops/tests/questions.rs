use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

fn item(name: &str) -> FailedItem {
    FailedItem {
        question: 0,
        step: FailedStep::Copy,
        source: name.into(),
        destination: name.into(),
        cause: "refused".into(),
        others: true,
        retry: true,
        anyway: false,
        administrator: false,
        skips_trash: false,
        names: Vec::new(),
        count: 0,
    }
}

fn attended() -> Arc<Questions> {
    let questions = Arc::new(Questions::default());
    questions.attend(true);
    questions
}

/// The question shown, once there is one that is not `known`.
fn next_question(questions: &Questions, known: u64) -> FailedItem {
    let started = Instant::now();
    loop {
        if let Some(item) = questions.shown().filter(|item| item.question != known) {
            return item;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "no question");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn nobody_is_asked_when_nobody_answers() {
    let questions = Questions::default();
    assert_eq!(questions.ask(item("a"), None, &|| false), None);
    assert!(!questions.waiting());
}

#[test]
fn workers_that_fail_together_ask_one_after_the_other() {
    let questions = attended();
    std::thread::scope(|scope| {
        let asked: Vec<_> = ["a", "b", "c"]
            .map(|name| {
                let questions = questions.clone();
                scope.spawn(move || questions.ask(item(name), None, &|| false))
            })
            .into();
        let mut known = 0;
        let mut names = Vec::new();
        for _ in 0..3 {
            let shown = next_question(&questions, known);
            known = shown.question;
            names.push(shown.source);
            assert!(questions.answer(known, FailureAnswer::Skip));
        }
        names.sort();
        assert_eq!(names, ["a", "b", "c"].map(PathBuf::from));
        for answer in asked {
            assert_eq!(answer.join().unwrap(), Some(FailureAnswer::Skip));
        }
    });
    assert!(!questions.waiting());
}

#[test]
fn skipping_all_answers_the_questions_that_wait_and_the_next_ones() {
    let questions = attended();
    std::thread::scope(|scope| {
        let asked = ["a", "b"].map(|name| {
            let questions = questions.clone();
            scope.spawn(move || questions.ask(item(name), None, &|| false))
        });
        let first = next_question(&questions, 0);
        assert!(questions.answer(first.question, FailureAnswer::SkipAll));
        let mut answers = asked.map(|thread| thread.join().unwrap().unwrap());
        answers.sort_by_key(|answer| *answer == FailureAnswer::Skip);
        assert_eq!(answers, [FailureAnswer::SkipAll, FailureAnswer::Skip]);
    });
    assert_eq!(
        questions.ask(item("c"), None, &|| false),
        Some(FailureAnswer::Skip)
    );
    // An answer given late changes nothing.
    assert!(!questions.answer(1, FailureAnswer::Retry));
}

#[test]
fn a_stopped_operation_waits_for_no_answer() {
    let questions = attended();
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let asked =
            scope.spawn(|| questions.ask(item("a"), None, &|| stop.load(Ordering::Relaxed)));
        next_question(&questions, 0);
        stop.store(true, Ordering::Relaxed);
        assert_eq!(asked.join().unwrap(), None);
    });
    assert!(!questions.waiting());
}
