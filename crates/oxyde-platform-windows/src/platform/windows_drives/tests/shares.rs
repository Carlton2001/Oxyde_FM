use super::*;
use std::sync::mpsc::channel;

const SHORT: Duration = Duration::from_millis(200);

fn share(root: &str) -> Share {
    (root.into(), Some(r"\\server\share".into()))
}

fn details(label: &str) -> ShareDetails {
    ShareDetails {
        label: label.into(),
        total_bytes: 7,
        ..Default::default()
    }
}

#[test]
fn a_server_that_answers_is_awaited() {
    let shares = Shares::new(Duration::from_secs(60));
    shares.ask(&share("Y:"), || {
        std::thread::sleep(Duration::from_millis(50));
        details("live")
    });
    assert_eq!(shares.answer(&share("Y:")), details("live"));
}

#[test]
fn a_dead_server_keeps_its_last_answer_and_is_asked_once() {
    let shares = Shares::new(SHORT);
    let dead = share("Z:");
    assert_eq!(shares.answer(&dead), ShareDetails::default());
    shares.ask(&dead, || details("before"));
    assert_eq!(shares.answer(&dead), details("before"));

    let (answer, answers) = channel();
    shares.ask(&dead, move || answers.recv().unwrap());
    let started = Instant::now();
    assert_eq!(shares.answer(&dead), details("before"));
    assert!(started.elapsed() >= SHORT / 2);
    // Asked long ago: the next listings neither ask again nor wait.
    let started = Instant::now();
    shares.ask(&dead, || panic!("asked twice"));
    assert_eq!(shares.answer(&dead), details("before"));
    assert!(started.elapsed() < SHORT);

    answer.send(details("back")).unwrap();
    while shares.entries()[&dead].asked.is_some() {
        std::thread::yield_now();
    }
    assert_eq!(shares.answer(&dead), details("back"));
}

#[test]
fn another_share_on_the_same_letter_does_not_take_the_answer_of_the_first() {
    let shares = Shares::new(SHORT);
    shares.ask(&share("Z:"), || details("first"));
    shares.answer(&share("Z:"));
    let other = ("Z:".to_owned(), Some(r"\\other\share".to_owned()));
    let (answer, answers) = channel::<ShareDetails>();
    shares.ask(&other, move || answers.recv().unwrap_or_default());
    assert_eq!(shares.answer(&other), ShareDetails::default());
    assert_eq!(shares.entries().len(), 1);
    drop(answer);
}
