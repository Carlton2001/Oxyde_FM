use super::*;

const SESSION: [u8; 16] = [3; 16];

fn ack(pause: bool, turbo: bool) -> Frame {
    Frame::new(Message::Ack { pause, turbo })
}

fn chunk() -> Frame {
    Frame::data(Message::Chunk { id: 4, offset: 0 }, vec![7; 1000])
}

/// What the parent answers, in order, as bytes of one session.
fn replies(frames: &[Frame]) -> Vec<u8> {
    let mut wire = Wire::new(SESSION);
    let mut bytes = Vec::new();
    for frame in frames {
        wire.write(&mut bytes, frame).unwrap();
    }
    bytes
}

/// The replies to one request, and every frame the worker sent for it.
fn exchanged(frame: Frame, input: &[u8]) -> (io::Result<Frame>, bool, Vec<Message>) {
    let mut output = Vec::new();
    let mut client = Client::new(input, &mut output, SESSION);
    let result = client.exchange(frame);
    let turbo = client.turbo();
    let mut wire = Wire::new(SESSION);
    let mut sent = Vec::new();
    let mut output = output.as_slice();
    while !output.is_empty() {
        sent.push(wire.read(&mut output).unwrap().message);
    }
    (result, turbo, sent)
}

#[test]
fn a_request_is_one_round_trip() {
    let (reply, _, sent) = exchanged(chunk(), &replies(&[ack(false, false)]));
    assert_eq!(reply.unwrap(), ack(false, false));
    assert_eq!(sent, [chunk().message]);
}

#[test]
fn a_paused_request_is_confirmed_once_and_answered_after_resume() {
    let input = replies(&[
        ack(true, true),
        Frame::new(Message::Resume { turbo: true }),
        ack(false, false),
    ]);
    let (reply, turbo, sent) = exchanged(chunk(), &input);
    assert_eq!(reply.unwrap(), ack(false, false));
    // The control state comes from the pause, never from the acknowledged data.
    assert!(turbo);
    assert_eq!(sent, [chunk().message, Message::Paused]);
}

#[test]
fn a_request_may_wait_several_times() {
    let resume = || Frame::new(Message::Resume { turbo: false });
    let input = replies(&[
        ack(true, false),
        resume(),
        ack(true, false),
        resume(),
        ack(false, false),
    ]);
    let (reply, _, sent) = exchanged(chunk(), &input);
    assert_eq!(reply.unwrap(), ack(false, false));
    assert_eq!(sent, [chunk().message, Message::Paused, Message::Paused]);
}

#[test]
fn a_paused_checkpoint_is_answered_by_resume_alone() {
    let input = replies(&[
        ack(true, false),
        Frame::new(Message::Resume { turbo: true }),
    ]);
    let (reply, turbo, sent) = exchanged(Frame::new(Message::Checkpoint), &input);
    assert_eq!(reply.unwrap(), ack(false, false));
    assert!(turbo);
    assert_eq!(sent, [Message::Checkpoint, Message::Paused]);
}

#[test]
fn only_a_checkpoint_or_a_pause_changes_turbo() {
    let input = replies(&[ack(false, true), ack(false, false)]);
    let mut client = Client::new(input.as_slice(), Vec::new(), SESSION);
    client.exchange(Frame::new(Message::Checkpoint)).unwrap();
    client.exchange(chunk()).unwrap();
    assert!(client.turbo());
}

#[test]
fn a_pause_answered_out_of_order_or_with_data_is_refused() {
    let resume = |data| Frame {
        message: Message::Resume { turbo: false },
        data,
    };
    for wrong in [
        ack(false, false),
        ack(true, false),
        Frame::new(Message::Finished),
    ] {
        let (reply, ..) = exchanged(chunk(), &replies(&[ack(true, false), wrong]));
        assert_eq!(reply.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
    // The transport itself refuses to write such a frame.
    assert!(Wire::new(SESSION)
        .write(&mut Vec::new(), &resume(vec![1]))
        .is_err());
    // A second pause is never the answer to the request: only its own Resume brings one.
    let input = replies(&[ack(true, false), resume(Vec::new()), ack(true, false)]);
    let (reply, ..) = exchanged(chunk(), &input);
    assert!(reply.is_err());
}

#[test]
fn a_foreign_replayed_or_truncated_reply_is_refused() {
    let first = replies(&[ack(false, false)]);
    let mut foreign = first.clone();
    foreign[8] ^= 1;
    for input in [&foreign[..], &first[..first.len() - 1], &[]] {
        assert!(exchanged(chunk(), input).0.is_err());
    }
    let replayed = [first.clone(), first].concat();
    let mut client = Client::new(replayed.as_slice(), Vec::new(), SESSION);
    client.exchange(chunk()).unwrap();
    assert!(client.exchange(chunk()).is_err());
}
