//! PDF or video thumbnails in a bounded, sequential path session; no GPUI state.
use crate::utils::preview_protocol::{self, Reply};
use oxyde_preview_protocol::modes::icon::MAX_INPUT;
use std::io::{self, Read, Write};

/// `small` and `large` are the worker modes answering each request flag.
pub(super) fn run(small: &str, large: &str) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut consumed = 0;
    for id in 1u64..=32 {
        let mut header = [0u8; 5];
        match input.read_exact(&mut header) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            result => result?,
        }
        let length = u32::from_le_bytes(header[1..].try_into().unwrap()) as usize;
        if header[0] > 1 || length == 0 || length > MAX_INPUT.saturating_sub(consumed + 5) {
            return Err(io::Error::other("Invalid native preview request"));
        }
        consumed += 5 + length;
        let mut path = vec![0; length];
        input.read_exact(&mut path)?;
        let path = String::from_utf8(path).map_err(io::Error::other)?;
        let mode = if header[0] == 0 { small } else { large };
        let reply = crate::platform::thumbnails::worker_reply(
            mode,
            &crate::utils::path_text::decode(&path),
        );
        let failed = matches!(reply, Reply::Error { .. });
        let mut bytes = Vec::new();
        preview_protocol::encode(reply, &mut bytes)?;
        output.write_all(&id.to_le_bytes())?;
        output.write_all(&(bytes.len() as u32).to_le_bytes())?;
        output.write_all(&bytes)?;
        output.flush()?;
        if failed {
            return Ok(());
        }
    }
    Ok(())
}
