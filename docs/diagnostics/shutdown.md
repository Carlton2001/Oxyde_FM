# Shutdown

How Oxyde ends, and what to do if a process stays after its windows are gone.

## Contract to preserve

1. Close windows: secondary ones first, main ones 200 ms later (`main_windows::lifecycle::close_all`), so the close fade does not show them through. Closing one of several main windows is no shutdown.
2. Finish cleanup: history, temporary files, last preferences and geometry, then the thumbnails still to write (2 s bound).
3. Leave GPUI, stop Tokio with a bound, flush logs.
4. Call `Platform::finish_process_shutdown` last, then return from `main`.

| Platform | Final step |
| --- | --- |
| Windows | Stop the image, icon and native preview supervisors and the icon persistence queue (2 s bounds), delete the workers' shared copies |
| Linux | Wait up to 2 s for the portal's last replies |

`shutdown_returns_while_a_blocking_worker_is_still_running` checks Tokio's bounded stop.

### Preferences at quit

While GPUI's quit hook waits, it runs no foreground task, so the queued preference save would never write. The hook cancels that chain and writes the last snapshot on the blocking pool; a generation number stops an older write from replacing it. `main` waits for these writes after GPUI returns.

### Workers

Stateless workers flush their response and exit through `oxyde-worker-runtime`, which on Windows uses `TerminateProcess`: they load decoders and Shell handlers, whose DLLs then run no detach code. Linux workers are killed by a watcher thread when the parent's pipe closes.

Entry points: `crates/oxyde/src/main.rs`, `windows_impl.rs`, `linux_impl.rs`, `windows_preview_worker/`, `crates/oxyde-worker-runtime/src/`.

## Hang at exit in a graphics driver

The application also ended with `TerminateProcess` until 2026-12-24, because of this hang, seen on an Intel GPU after a PDF preview rendered by `Windows.Data.Pdf` in the application:

1. `ExitProcess` ends every other thread, then detaches the DLLs.
2. A static destructor of `Windows.Data.Pdf.dll` (`s_pdfStaticsInstance`) releases its D3D11 device.
3. The Intel driver (`igd10um64xe.DLL`), destroying the device's state, busy-waits for a completion counter to reach a value one above the current one.
4. Nothing advances it: presumably one of the threads already ended.

Retested on the same machine with driver 32.0.101.7095: the code of that time hung 2 times out of 2. The application without `TerminateProcess`, which no longer loads that library, exited 300 times out of 300 after PDF thumbnails and the Viewer. Shell extensions, hover previews and media playback were not exercised.

A library loaded into the application that releases a graphics device at detach would bring the hang back.

## If a process stays

1. Read the end of `oxyde.log` next to `config.json` (usually `%APPDATA%\Oxyde`, `data` when portable) and note the session PID.
2. Look for `application cleanup complete; final process exit`. If this step is missing, investigate the last step reached; if present, the hang is in the native exit.
3. Also check WMI and `tasklist`. Absence from `Get-Process` is not enough to conclude the process ended.
4. Capture the stack or a dump before killing the process.

A thread waiting for a server that no longer answers stays in the system until its call returns, 40 s and more on a Windows share: the process then outlives its windows by as much. Its single instance is released already, so that Oxyde opens again at once.
