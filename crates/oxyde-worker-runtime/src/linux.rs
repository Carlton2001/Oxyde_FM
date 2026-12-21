use std::io;

/// Worker side: end with Oxyde even while a decoder holds the main thread. Oxyde holds
/// the other end of standard input until it lets the worker go; neither the parent's
/// death signal, tied to its spawning thread, nor the parent process, hidden by the
/// sandbox's own, can tell.
pub fn initialize_preview_worker() -> io::Result<()> {
    use rustix::event::{poll, PollFd, PollFlags};
    use std::os::fd::AsFd;
    std::thread::spawn(|| {
        let input = io::stdin();
        let input = input.as_fd();
        // Only the end of the pipe wakes it: the data is left to the worker.
        let mut descriptors = [PollFd::new(&input, PollFlags::empty())];
        while matches!(
            poll(&mut descriptors, None),
            Ok(0) | Err(rustix::io::Errno::INTR)
        ) {}
        let _ =
            rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::KILL);
    });
    Ok(())
}

/// Linux returns normally after the caller has flushed the response.
pub fn finish_process_shutdown() -> Result<(), String> {
    Ok(())
}
