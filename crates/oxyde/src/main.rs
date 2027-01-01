#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
mod icon_session_worker;
mod services;
mod updates;

use gpui::*;
use oxyde_config::models::{preferences::DateFormat, AppConfig, ConfigManager};
use oxyde_platform_api::platform::InstanceClaim;
use oxyde_ui::app::OxydeApp;
use std::sync::atomic::{AtomicBool, Ordering};

/// The services of the system Oxyde runs on.
#[cfg(target_os = "linux")]
use oxyde_platform_linux::platform as native;
#[cfg(target_os = "windows")]
use oxyde_platform_windows::platform as native;

static SHUTDOWN_STARTED: AtomicBool = AtomicBool::new(false);
static SHUTDOWN_FINISHED: AtomicBool = AtomicBool::new(false);
static SHUTDOWN_STAGE: std::sync::Mutex<&str> = std::sync::Mutex::new("not started");

/// What to tell the user when the interface thread panics before the first main window,
/// which clears it.
static UNOPENED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Shown from a thread of its own: a native message box would run the interface thread's
/// tasks in the middle of its panic.
fn report_unopened(info: &std::panic::PanicHookInfo) {
    let Some(advice) = UNOPENED.lock().ok().and_then(|mut advice| advice.take()) else {
        return;
    };
    let cause = info.payload_as_str().unwrap_or_default();
    let message = format!("{advice}\n\n{cause}");
    let shown = std::thread::Builder::new()
        .name("startup-error".into())
        .spawn(move || native::platform().show_startup_error("Oxyde", &message));
    if let Ok(shown) = shown {
        let _ = shown.join();
    }
}

fn trace_shutdown_stage(stage: &'static str) {
    if let Ok(mut current) = SHUTDOWN_STAGE.lock() {
        *current = stage;
    }
    log::info!("shutdown: {stage}");
}

fn trace_shutdown_request(source: &'static str) {
    log::info!("shutdown requested: {source}");
    if SHUTDOWN_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    trace_shutdown_stage("waiting for GPUI quit hook");
    // Independent of GPUI and Tokio: still reports if either executor is stuck.
    if let Err(error) = std::thread::Builder::new()
        .name("shutdown-diagnostics".into())
        .spawn(|| {
            let started = std::time::Instant::now();
            while !SHUTDOWN_FINISHED.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_secs(3));
                if SHUTDOWN_FINISHED.load(Ordering::SeqCst) {
                    break;
                }
                let stage = SHUTDOWN_STAGE
                    .lock()
                    .map(|stage| *stage)
                    .unwrap_or("unknown");
                log::warn!(
                    "shutdown still pending after {:?}; last stage: {stage}",
                    started.elapsed()
                );
            }
        })
    {
        log::warn!("Cannot start shutdown diagnostics: {error}");
    }
}

/// Bytes one session may add to the log: a fault repeating at full speed once wrote 5.6 GB.
const LOG_SESSION_LIMIT: u64 = 32 * 1024 * 1024;

/// The log file, which drops what a session writes past `LOG_SESSION_LIMIT`.
struct SessionLog {
    file: std::fs::File,
    left: u64,
}

impl std::io::Write for SessionLog {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Ok(buffer.len());
        }
        if buffer.len() as u64 > self.left {
            self.left = 0;
            self.file.write_all(
                b"Log size limit reached: this session's later messages are dropped.\n",
            )?;
            return Ok(buffer.len());
        }
        self.left -= buffer.len() as u64;
        self.file.write_all(buffer)?;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn initialize_logging() {
    use std::io::Write;
    let mut logger =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"));
    logger
        .filter_module("oxyde", log::LevelFilter::Info)
        .format(|buffer, record| {
            // GPUI's `log_err` names no target outside a `crates/` tree: name its line instead.
            let location = record.target().is_empty().then(|| {
                format!(
                    "{}:{}",
                    record.file().unwrap_or("?"),
                    record.line().unwrap_or(0)
                )
            });
            writeln!(
                buffer,
                "{} [{:?}] {} {}: {}",
                buffer.timestamp_millis(),
                std::thread::current().id(),
                record.level(),
                location.as_deref().unwrap_or(record.target()),
                record.args()
            )
        });
    let log_file = ConfigManager::config_path().ok().and_then(|config| {
        let directory = config.parent()?;
        std::fs::create_dir_all(directory).ok()?;
        let path = directory.join("oxyde.log");
        // Only when no other Oxyde writes the log: a later launch handed to the running
        // one must not rename the file under it.
        let writers = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(directory.join("oxyde.log.lock"))
            .ok();
        let alone = writers.as_ref().is_some_and(|lock| lock.try_lock().is_ok());
        if alone && std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() > 2 * 1024 * 1024)
        {
            let previous = directory.join("oxyde.previous.log");
            let _ = std::fs::remove_file(&previous);
            let _ = std::fs::rename(&path, previous);
        }
        // Each process writing the log holds the lock shared until it exits.
        if let Some(lock) = writers {
            let _ = lock.unlock();
            if lock.lock_shared().is_ok() {
                std::mem::forget(lock);
            }
        }
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok()
            .map(|file| (path, file))
    });
    let path = log_file.as_ref().map(|(path, _)| path.clone());
    if let Some((_, file)) = log_file {
        logger.target(env_logger::Target::Pipe(Box::new(SessionLog {
            file,
            left: LOG_SESSION_LIMIT,
        })));
    }
    logger.init();
    log::info!(
        "session start; pid={}; version={}; log={path:?}",
        std::process::id(),
        env!("CARGO_PKG_VERSION")
    );
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        previous_hook(info);
        // The interface thread takes the file choosers down with it: applications
        // waiting on one get the system's instead, before the process ends.
        if std::thread::current().name() == Some("main") {
            native::platform().hand_off_file_choosers();
            report_unopened(info);
        }
    }));
}

/// How long the first window may wait for the system's mode, which a desktop that is up
/// tells in milliseconds. Later, the theme changes once it is known.
const SYSTEM_MODE_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

/// What the uninstaller runs: folders go back to the program Oxyde replaced.
#[cfg(target_os = "windows")]
const RESTORE_FOLDER_HANDLER: &str = "--restore-folder-handler";

/// Leaves the menus of folders, and gives folders back only when this copy is the one
/// they open with: another copy keeps its choice.
#[cfg(target_os = "windows")]
fn restore_folder_handler() {
    let platform = native::platform();
    platform.withdraw_from_folder_menus();
    platform.withdraw_from_file_choosers();
    if platform.opens_folders_by_default() == Some(true) {
        let kept = ConfigManager::config_path()
            .ok()
            .and_then(|path| ConfigManager::read_from_path(&path).ok())
            .and_then(|config| config.folder_handler_before);
        if let Err(error) = platform.open_folders_by_default(false, kept.as_deref()) {
            log::warn!("Cannot give folders back before uninstalling: {error}");
        }
    }
    log::logger().flush();
}

/// Assembles the interactive process and its auxiliary modes before dispatch.
fn install() {
    native::install();
    oxyde_ui::thumbnail_readers::install();
    oxyde_archive::systems::archive_operations::install();
}

fn main() {
    install();
    // Staging folders of this process and of its workers are noted, so the next
    // start can remove those an ended process left.
    oxyde_fs::systems::staging_journal::enable();
    #[cfg(target_os = "windows")]
    if icon_session_worker::run_if_requested() {
        return;
    }
    if oxyde_ui::preview_worker::run_if_requested() {
        return;
    }
    #[cfg(target_os = "windows")]
    if native::run_format_helper_if_requested() {
        return;
    }
    let idle_gpus = native::platform().prefer_display_gpu();
    let open_file_limit = native::platform().raise_open_file_limit();
    if let Err(error) = oxyde_platform_api::app_paths::initialize() {
        let platform = native::platform();
        let locale = platform.regional_locale().unwrap_or_default();
        let i18n = oxyde_ui::i18n::I18n::for_language(oxyde_ui::i18n::Language::from_id(&locale));
        platform.show_startup_error(
            "Oxyde",
            &format!(
                "{}\n\n{error}",
                i18n.text(oxyde_ui::i18n::Message::StorageUnavailable)
            ),
        );
        return;
    }
    initialize_logging();
    #[cfg(target_os = "windows")]
    if std::env::args_os().any(|argument| argument == RESTORE_FOLDER_HANDLER) {
        restore_folder_handler();
        return;
    }
    let startup_locations = native::platform().startup_locations();
    let for_file_chooser = native::platform().started_for_file_chooser();
    // A later launch hands its locations to the running Oxyde and opens no window.
    let instance_requests = match native::platform().claim_instance(&startup_locations) {
        InstanceClaim::Forwarded => {
            if for_file_chooser {
                log::info!("file chooser portal handed to the running Oxyde");
            } else {
                log::info!("locations handed to the running Oxyde: {startup_locations:?}");
            }
            log::logger().flush();
            return;
        }
        InstanceClaim::Relay => {
            native::platform().relay_file_chooser();
            log::logger().flush();
            return;
        }
        InstanceClaim::First(requests) => Some(requests),
        // Nothing could reach a file chooser started without the session bus.
        InstanceClaim::Alone if for_file_chooser => return,
        InstanceClaim::Alone => None,
    };
    native::platform().identify_process();
    if let Some(drivers) = idle_gpus {
        log::info!("Vulkan drivers disabled: {drivers}");
    }
    if let Some(change) = open_file_limit {
        log::info!("{change}");
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime");
    let guard = runtime.enter();

    // Asked while the preferences load: the first window opens in the system's mode.
    let (tell_mode, system_mode) = std::sync::mpsc::channel();
    std::thread::spawn(move || tell_mode.send(native::platform().prefers_dark()));

    let config_path = ConfigManager::config_path().ok();
    let (mut config, load_failed) = match config_path.as_deref() {
        Some(path) => match ConfigManager::read_from_path(path) {
            Ok(config) => (config, false),
            Err(error) => {
                log::warn!("Cannot load preferences: {error:?}");
                (AppConfig::default(), true)
            }
        },
        None => (AppConfig::default(), true),
    };

    let initialize_date_format = DateFormat::from_id(&config.date_format).is_none();
    let date_format = DateFormat::from_id(&config.date_format).unwrap_or_else(|| {
        DateFormat::for_locale(&native::platform().regional_locale().unwrap_or_default())
    });
    config.date_format = date_format.as_str().into();
    // The shared native folder icons are ready before any file list is painted.
    // No file operation blocks navigation: the first window does not exist yet.
    let folder_icons =
        oxyde_ui::components::icons::prepare_system_folder_icons(config.use_system_icons);
    let asset_source = oxyde_ui::assets::EmbeddedAssetSource::new();
    // A file chooser's window is not Oxyde's own: the application asking gets the
    // system's instead.
    if !for_file_chooser {
        let language = oxyde_ui::i18n::Language::from_id(&config.language);
        if let Ok(mut unopened) = UNOPENED.lock() {
            let i18n = oxyde_ui::i18n::I18n::for_language(language);
            let advice = i18n.text(oxyde_ui::i18n::Message::WindowUnavailable);
            *unopened = Some(advice.to_string());
        }
    }
    gpui_platform::application()
        .with_assets(asset_source)
        .run(move |cx| {
            oxyde_ui::memory_diagnostics::start(cx);
            cx.set_global(folder_icons);
            let assets = oxyde_ui::assets::EmbeddedAssetSource::new();
            assets.load_fonts(cx).expect("fonts could not be loaded");
            let system_dark = config
                .theme_follows_system
                .then(|| system_mode.recv_timeout(SYSTEM_MODE_WAIT).ok())
                .flatten();
            let selection =
                oxyde_ui::theme::ThemeSelection::from_config(&config, system_dark.flatten());
            selection.write_to(&mut config);
            cx.set_global(oxyde_ui::theme::OxydeTheme::for_choice(
                selection.shown(),
                &config.custom_themes,
                oxyde_ui::theme::ColorVision::from_id(&config.color_vision),
            ));
            cx.set_global(oxyde_ui::i18n::I18n::for_language(
                oxyde_ui::i18n::Language::from_id(&config.language),
            ));
            cx.set_global(oxyde_ui::format::DateFormatPreference(date_format));
            cx.set_global(oxyde_ui::format::VolumeNames(config.volume_names.clone()));
            // Text fields handle their own editing actions; file shortcuts are
            // handled by the explorer only while its focus handle is focused.
            oxyde_ui::components::input::bind_keys(cx);
            oxyde_ui::app::main_windows::lifecycle::end_with_last_window(cx);
            let services = services::services();
            let app = cx.new(|cx| OxydeApp::new(config, config_path, load_failed, services, cx));
            oxyde_ui::app::main_windows::follow_window_scope(&app, cx);
            let operations_panel = cx.new(|cx| {
                oxyde_ui::components::operations::OperationsPanelView::new(app.clone(), cx)
            });
            app.update(cx, |this, cx| {
                this.handle = Some(app.clone());
                this.operations_panel_view = Some(operations_panel);
                this.refresh_system_menus(cx);
                // Also removes a dialog registration whose library is gone, which would
                // leave other applications without Open and Save dialogs.
                this.refresh_file_chooser_setting(cx);
                // Settings restored with the session show this choice too.
                this.refresh_folder_handler(cx);
                match instance_requests {
                    // The only Oxyde: its session stays, with the received locations added.
                    Some(requests) => {
                        this.add_startup_locations(&startup_locations);
                        this.receive_instance_requests(requests, cx);
                    }
                    // Another process may own the session: show only what this one received.
                    None => this.show_only_locations(&startup_locations),
                }
                if initialize_date_format && !load_failed {
                    this.save_preferences(cx);
                }
                this.recover_interrupted_operations(cx);
                match system_dark {
                    Some(dark) => this.learn_system_mode(dark, cx),
                    // Not needed yet, or late.
                    None => cx
                        .spawn(async move |app, cx| {
                            let answer = cx
                                .background_executor()
                                .spawn(async move { system_mode.recv().ok().flatten() });
                            let dark = answer.await;
                            let _ = app.update(cx, |app, cx| app.learn_system_mode(dark, cx));
                        })
                        .detach(),
                }
            });
            if for_file_chooser {
                // Started by the bus for the portal: an Oxyde left without a window, and
                // without a call to answer, does not stay in the background.
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(30))
                        .await;
                    cx.update(|cx| {
                        if cx.windows().is_empty() {
                            oxyde_ui::app::main_windows::lifecycle::end_when_unused(cx);
                        }
                    });
                })
                .detach();
            } else {
                // Tells the user and ends Oxyde itself when no window opens.
                oxyde_ui::app::main_windows::lifecycle::open(app, cx);
                // After the first listing, which has the disk to itself until then.
                let executor = cx.background_executor().clone();
                cx.background_executor()
                    .spawn(async move {
                        executor.timer(std::time::Duration::from_secs(1)).await;
                        native::platform().warm_thumbnails();
                        let now = std::time::SystemTime::now();
                        updates::remove_old_downloads(&std::env::temp_dir(), now);
                        // Once that first one, longer to prepare, is likely ready.
                        executor.timer(std::time::Duration::from_secs(4)).await;
                        native::platform().warm_archive_listings();
                    })
                    .detach();
                if let Ok(mut unopened) = UNOPENED.lock() {
                    *unopened = None;
                }
            }
        });
    trace_shutdown_stage("GPUI event loop returned");
    oxyde_ui::app::shutdown::finish_pending_cleanup();
    drop(guard);
    shutdown_runtime(runtime);
    trace_shutdown_stage("application cleanup complete; final process exit");
    SHUTDOWN_FINISHED.store(true, Ordering::SeqCst);
    log::logger().flush();
    if let Err(error) = native::platform().finish_process_shutdown() {
        log::error!("Final process exit failed: {error}");
        log::logger().flush();
    }
}

fn shutdown_runtime(runtime: tokio::runtime::Runtime) {
    trace_shutdown_stage("Tokio shutdown started");
    // GPUI has already run the quit hooks (including preference saving).
    // Blocking filesystem / shell workers cannot be aborted by Tokio and may
    // be stuck in an OS call. Dropping the runtime would wait for them forever.
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    trace_shutdown_stage("Tokio shutdown completed");
}

#[cfg(test)]
#[path = "tests/portable_storage.rs"]
mod portable_storage_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn shutdown_returns_while_a_blocking_worker_is_still_running() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .build()
            .unwrap();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (finished_tx, finished_rx) = std::sync::mpsc::channel();
        runtime.spawn_blocking(move || {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            finished_tx.send(()).unwrap();
        });
        started_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();

        let (shutdown_tx, shutdown_rx) = std::sync::mpsc::channel();
        let shutdown = std::thread::spawn(move || {
            super::shutdown_runtime(runtime);
            shutdown_tx.send(()).unwrap();
        });
        let result = shutdown_rx.recv_timeout(std::time::Duration::from_secs(5));

        // Keep the worker blocked until the deadline, then release it even on
        // failure so a regression fails the test instead of hanging the suite.
        release_tx.send(()).unwrap();
        finished_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        shutdown.join().unwrap();
        assert!(
            result.is_ok(),
            "runtime shutdown waited for a blocked worker"
        );
    }
}

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    install();
}
