use std::io;

/// Establish native DPI awareness before creating any preview resources.
pub fn initialize_preview_worker() -> io::Result<()> {
    use windows::Win32::UI::HiDpi::*;
    // The headless executable has not created any UI/DPI-dependent resource.
    // Match GPUI's native awareness instead of Windows virtualizing PDF sizes.
    match unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } {
        Ok(()) => Ok(()),
        Err(_)
            if unsafe { GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext()) }
                == DPI_AWARENESS_PER_MONITOR_AWARE =>
        {
            Ok(())
        }
        Err(error) => Err(io::Error::other(error.to_string())),
    }
}

/// Final exit after application cleanup or a flushed worker reply.
pub fn finish_process_shutdown() -> Result<(), String> {
    shutdown_with(0)
}

/// Report a failed handle request to the parent instead of an empty reply.
pub fn finish_failed_worker_shutdown() -> Result<(), String> {
    shutdown_with(1)
}

fn shutdown_with(code: u32) -> Result<(), String> {
    // A captured shutdown dump showed the final thread spinning in Intel's
    // igd10um64xe through d3d11 / Windows.Data.Pdf during process detach,
    // after main, GPUI and Tokio had finished. ExitProcess (including
    // std::process::exit) still invokes those DLL callbacks.
    // All application cleanup must have completed before reaching this API.
    unsafe {
        windows::Win32::System::Threading::TerminateProcess(
            windows::Win32::System::Threading::GetCurrentProcess(),
            code,
        )
        .map_err(|error| error.to_string())
    }
}
