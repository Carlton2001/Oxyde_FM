//! Headless codec dispatch: no native paths, user state, caches, or GPUI.
use oxyde_archive_protocol::utils::archive_io_failure::error_frame;
use oxyde_archive_protocol::utils::archive_io_protocol::{invalid, Frame, Message, Wire, FLAG};
use oxyde_archive_protocol::utils::archive_io_stream::Exchange;
use oxyde_archive_protocol::utils::archive_limits::PauseClock;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};

pub struct Client<R, W> {
    input: R,
    output: W,
    wire: Wire,
    turbo: bool,
    pauses: PauseClock,
}
impl<R: Read, W: Write> Client<R, W> {
    pub fn new(input: R, output: W, session: [u8; 16]) -> Self {
        Self {
            input,
            output,
            wire: Wire::new(session),
            turbo: false,
            pauses: PauseClock::default(),
        }
    }
    fn perform(&mut self, frame: Frame) -> io::Result<Frame> {
        let checkpoint = frame.message == Message::Checkpoint;
        self.wire.write(&mut self.output, &frame)?;
        loop {
            let reply = self.wire.read(&mut self.input)?;
            let Message::Ack { pause: true, turbo } = reply.message else {
                return Ok(reply);
            };
            self.turbo = turbo;
            // As the parent does, count the pause from its confirmation to Resume.
            self.pauses.pause();
            self.wire
                .write(&mut self.output, &Frame::new(Message::Paused))?;
            let resumed = self.wire.read(&mut self.input)?;
            self.pauses.resume();
            let Message::Resume { turbo } = resumed.message else {
                return Err(invalid());
            };
            if !resumed.data.is_empty() {
                return Err(invalid());
            }
            self.turbo = turbo;
            if checkpoint {
                return Ok(Frame::new(Message::Ack {
                    pause: false,
                    turbo: self.turbo,
                }));
            }
        }
    }
}
/// Every frame is a rendezvous: before any effect, the parent checks cancellation, the
/// deadline and memory pressure, and answers a requested pause instead, keeping the frame
/// until Resume, and again each time the user has to decide about it. A request therefore needs
/// no Checkpoint of its own before it; the codecs send those while they compute, which also
/// refresh the Turbo state.
impl<R: Read, W: Write> Exchange for Client<R, W> {
    fn exchange(&mut self, frame: Frame) -> io::Result<Frame> {
        let checkpoint = frame.message == Message::Checkpoint;
        let reply = self.perform(frame)?;
        if let Message::Ack {
            pause: false,
            turbo,
        } = reply.message
        {
            if checkpoint {
                self.turbo = turbo;
            }
            return Ok(Frame::new(Message::Ack {
                pause: false,
                turbo: false,
            }));
        }
        Ok(reply)
    }
    fn turbo(&self) -> bool {
        self.turbo
    }
    fn pauses(&self) -> PauseClock {
        self.pauses.clone()
    }
}

pub fn run_if_requested() -> bool {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
        return false;
    }
    let result = (|| -> io::Result<()> {
        let mut input = io::stdin();
        let mut gate = [0];
        input.read_exact(&mut gate)?;
        if gate != [0xA7] {
            return Err(invalid());
        }
        #[cfg(not(target_os = "windows"))]
        oxyde_worker_runtime::initialize_preview_worker()?;
        let session = arguments
            .next()
            .and_then(|arg| arg.into_string().ok())
            .ok_or_else(invalid)?;
        if arguments.next().is_some() {
            return Err(invalid());
        }
        let session = *uuid::Uuid::parse_str(&session)
            .map_err(|_| invalid())?
            .as_bytes();
        let mut client = Client::new(input, io::stdout(), session);
        let start = client.wire.read(&mut client.input)?;
        let Message::Start { operation } = start.message else {
            return Err(invalid());
        };
        if !start.data.is_empty() {
            return Err(invalid());
        }
        let connection = Arc::new(Mutex::new(client));
        if let Err(error) =
            oxyde_archive_codec::commands::archive_io_codec::run(connection.clone(), operation)
        {
            let mut client = connection.lock().map_err(|_| invalid())?;
            // The parent treats this as terminal and kills the session. Do not
            // demand another checkpoint/ack when reporting a failed conversation.
            let client = &mut *client;
            client
                .wire
                .write(&mut client.output, &error_frame(&error))?;
        }
        connection.lock().map_err(|_| invalid())?.output.flush()?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = writeln!(io::stderr(), "Archive IO worker failed: {error}");
    }
    let _ = oxyde_worker_runtime::finish_process_shutdown();
    true
}

#[cfg(test)]
#[path = "archive_io_worker/tests/exchange.rs"]
mod tests;
