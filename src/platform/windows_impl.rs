use super::windows_com::ComApartment;
use super::{Platform, ThreadPriority};

pub struct WindowsPlatform;
pub fn install() {
    static INSTANCE: super::Target = super::Target(&WindowsPlatform);
    oxyde_platform_api::platform::install(&INSTANCE);
}

impl WindowsPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl Platform for WindowsPlatform {
    fn office_text_preview(&self, path: String) -> Result<String, crate::models::CommandError> {
        super::thumbnails::get_office_text_preview(path)
    }
    fn office_document(&self, path: String) -> Result<String, crate::models::CommandError> {
        super::thumbnails::get_office_document(path)
    }
    fn process_memory_snapshot(&self) -> Result<super::ProcessMemorySnapshot, String> {
        super::memory::read_windows()
    }
    fn place_viewer_controls(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
        rect: [i32; 4],
        visible: bool,
    ) -> Result<(), String> {
        super::windows_viewer_controls::place(window, owner, rect, visible, false)
    }
    fn place_viewer_overlay(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
        rect: [i32; 4],
        visible: bool,
    ) -> Result<(), String> {
        super::windows_viewer_controls::place(window, owner, rect, visible, true)
    }
    fn release_viewer_overlays(&self, owner: raw_window_handle::RawWindowHandle) {
        super::windows_viewer_controls::release_overlays(owner)
    }
    fn cursor_client_position(
        &self,
        handle: raw_window_handle::RawWindowHandle,
    ) -> Option<[i32; 2]> {
        super::windows_viewer_controls::cursor_client_position(handle)
    }
    fn show_window_system_menu(
        &self,
        window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        super::windows_system_menu::show(window)
    }
    fn set_taskbar_progress(
        &self,
        window: raw_window_handle::RawWindowHandle,
        progress: super::TaskbarProgress,
    ) {
        super::windows_taskbar_progress::set(window, progress)
    }
    fn viewer_image_cursor(
        &self,
        handle: raw_window_handle::RawWindowHandle,
        zooming: bool,
        dragging: bool,
    ) {
        if let raw_window_handle::RawWindowHandle::Win32(handle) = handle {
            super::windows_pointer::set_image_cursor(
                windows::Win32::Foundation::HWND(handle.hwnd.get() as *mut _),
                zooming,
                dragging,
            );
        }
    }
    fn viewer_media_parent(&self, handle: raw_window_handle::RawWindowHandle) -> Option<u64> {
        match handle {
            raw_window_handle::RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as u64),
            _ => None,
        }
    }

    fn run_viewer_media_worker(&self, path: &std::path::Path) -> std::io::Result<()> {
        super::windows_viewer_media::run(path)
    }
    fn warm_viewer_images(&self) {
        super::windows_preview_worker::warm_viewer_images()
    }
    fn release_viewer_images(&self) {
        super::windows_preview_worker::release_viewer_images()
    }

    fn run_pdf_session_worker(&self, path: &std::path::Path) -> std::io::Result<()> {
        super::windows_pdf_session::run(path)
    }
    fn run_pdf_preview_session_worker(&self) -> std::io::Result<()> {
        super::windows_pdf_session::run_previews()
    }
    fn file_kind_for_extension(
        &self,
        extension: &str,
    ) -> Option<crate::models::file_entry::NativeFileKind> {
        super::windows_file_kind::for_extension(extension)
    }

    fn file_name_rules(&self, directory: &std::fs::File) -> std::io::Result<super::FileNameRules> {
        super::windows_file_names::rules(directory)
    }

    fn cloud_status_probe(&self, directory: &std::path::Path) -> Option<super::CloudStatusProbe> {
        Some(super::windows_cloud_status::probe(directory))
    }
    fn cloud_folder_contents_ready(
        &self,
        path: &std::path::Path,
        availability: crate::models::CloudAvailability,
    ) -> Option<bool> {
        super::windows_cloud_status::folder_contents_ready(path, availability)
    }
    fn cloud_availability_commands(
        &self,
        path: &str,
    ) -> Result<Vec<crate::models::CloudAvailability>, String> {
        super::windows_shell::cloud_availability::available(path).map_err(|error| error.to_string())
    }
    fn set_cloud_availability(
        &self,
        path: &str,
        availability: crate::models::CloudAvailability,
    ) -> Result<(), String> {
        super::windows_shell::cloud_availability::execute(path, availability)
            .map_err(|error| error.to_string())
    }
    fn cloud_sync_roots(&self) -> Vec<crate::models::QuickAccessItem> {
        super::windows_cloud_roots::folders()
    }
    fn wsl_distributions(&self) -> Vec<crate::models::SidebarNode> {
        super::windows_wsl::distributions()
    }
    fn installation(&self) -> super::Installation {
        super::Installation::SelfUpdating {
            manifest_key: "windows-x86_64",
            signature: super::ReleaseSignature::Minisign,
        }
    }
    fn download(&self, url: &str, limit: usize) -> std::io::Result<Vec<u8>> {
        super::windows_download::download(url, limit)
    }
    fn office_search_text(
        &self,
        path: &std::path::Path,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> std::io::Result<String> {
        super::windows_office_search::run(path, checkpoint)
    }
    fn launch_update(&self, setup: &std::path::Path) -> std::io::Result<()> {
        super::windows_process_launch::spawn_update(setup).map(drop)
    }

    fn show_startup_error(&self, title: &str, message: &str) {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let title = HSTRING::from(title);
        let message = HSTRING::from(message);
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(message.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    fn startup_locations(&self) -> Vec<String> {
        let current = std::env::current_dir().unwrap_or_default();
        super::windows_startup::locations(std::env::args_os().skip(1), &current)
    }
    fn claim_instance(&self, locations: &[String]) -> super::InstanceClaim {
        super::windows_instance::claim(locations)
    }
    fn release_instance(&self) {
        super::windows_instance::release()
    }
    fn started_for_file_chooser(&self) -> bool {
        std::env::args_os()
            .any(|argument| argument == super::windows_file_dialog::relay::FOR_DIALOG)
    }
    fn answering_file_chooser(&self) -> bool {
        super::windows_file_dialog::answering()
    }
    fn chooses_files(&self) -> Option<bool> {
        super::windows_file_dialog::registration::repair();
        super::windows_file_dialog::registration::enabled()
    }
    fn choose_files(&self, enabled: bool) -> Result<(), String> {
        super::windows_file_dialog::registration::set(enabled)
    }
    fn withdraw_from_file_choosers(&self) {
        super::windows_file_dialog::registration::withdraw()
    }
    fn identify_process(&self) {
        super::windows_jump_list::identify()
    }
    fn identify_main_window(
        &self,
        window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        let window = super::windows_file_drag::hwnd(window)?;
        super::windows_relaunch::set(window, super::windows_jump_list::IDENTITY)
    }
    fn set_taskbar_menu(&self, menu: &super::TaskbarMenu) {
        // Calls come from detached tasks: one at a time, and an older menu never
        // replaces a newer one that was written first.
        static ISSUED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        static WRITTEN: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
        let ticket = ISSUED.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let mut written = WRITTEN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if ticket < *written {
            return;
        }
        *written = ticket;
        if let Err(error) = super::windows_jump_list::set(menu) {
            log::warn!("Cannot list the taskbar menu: {error}");
        }
    }
    fn refresh_folder_menus(&self, label: &str) {
        super::windows_folder_handler::refresh_menu(label);
        // At start too: Win+E, which Explorer takes back on Windows 11 26H2.
        super::windows_folder_handler::keep_win_e();
    }
    fn withdraw_from_folder_menus(&self) {
        super::windows_folder_handler::withdraw_menu()
    }
    fn offers_terminal(&self) -> bool {
        super::windows_terminal::offers()
    }
    fn open_terminal(&self, path: &str) -> Result<(), String> {
        super::windows_terminal::open(path)
    }
    fn offers_open_with(&self) -> bool {
        true
    }
    fn open_with_choices(
        &self,
        paths: &[String],
    ) -> Result<Vec<crate::models::ApplicationChoice>, String> {
        let paths = paths.to_vec();
        super::windows_open_with::on_own_thread(move || super::windows_open_with::choices(&paths))
    }
    /// Windows makes an application the default from its own chooser only.
    fn open_with(&self, id: &str, paths: &[String], _remember: bool) -> Result<(), String> {
        let (id, paths) = (id.to_owned(), paths.to_vec());
        super::windows_open_with::on_own_thread(move || {
            super::windows_open_with::launch(&id, &paths)
        })
    }
    fn open_with_applies(&self, paths: &[String]) -> bool {
        super::windows_open_with::shared_extension(paths).is_some()
    }
    fn choose_open_with_application(
        &self,
        paths: &[String],
        owner: Option<raw_window_handle::RawWindowHandle>,
    ) -> bool {
        let owner = match owner {
            Some(raw_window_handle::RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
            _ => 0,
        };
        let paths = paths.to_vec();
        let started = std::thread::Builder::new()
            .name("oxyde-open-with".into())
            .spawn(move || {
                let owner = windows::Win32::Foundation::HWND(owner as *mut std::ffi::c_void);
                if let Err(error) = super::windows_open_with::choose(&paths, owner) {
                    log::warn!("Cannot show the Open With chooser: {error}");
                }
            });
        // Without its thread, Oxyde's prompt offers the choice instead.
        if let Err(error) = &started {
            log::warn!("Cannot start the Open With chooser: {error}");
        }
        started.is_ok()
    }
    fn opens_folders_by_default(&self) -> Option<bool> {
        super::windows_folder_handler::enabled()
    }
    fn open_folders_by_default(
        &self,
        enabled: bool,
        previous: Option<&str>,
    ) -> Result<Option<String>, String> {
        super::windows_folder_handler::set(enabled, previous)
    }
    fn check_broker_pressure(&self) -> std::io::Result<()> {
        super::windows_resource_pressure::check()
    }
    fn protected_temporary_dir(&self) -> std::io::Result<std::path::PathBuf> {
        super::windows_temporary::protected_dir()
    }
    fn cache_proof_key(&self, path: &std::path::Path) -> std::io::Result<[u8; 32]> {
        super::windows_cache_proof::key::load(path)
    }
    fn seal_cache_proof(
        &self,
        bytes: &[u8],
        key: &[u8; 32],
        protect: bool,
    ) -> std::io::Result<Vec<u8>> {
        super::windows_cache_proof::transform(bytes, key, protect)
    }
    fn watch_broker_io(
        &self,
        remaining: std::time::Duration,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        pause: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> std::io::Result<super::IoCancellationGuard> {
        super::windows_broker_cancellation::watch(remaining, cancel, pause)
    }
    fn suspend_broker_io_cancellation(&self) -> super::IoCancellationGuard {
        super::windows_broker_cancellation::suspend()
    }
    fn run_archive_io_worker(
        &self,
        operation: crate::utils::archive_io_protocol::Operation,
        controls: &dyn Fn() -> std::io::Result<crate::utils::archive_io_protocol::Control>,
        handler: &mut dyn FnMut(
            crate::utils::archive_io_protocol::Frame,
        )
            -> std::io::Result<crate::utils::archive_io_protocol::Frame>,
    ) -> std::io::Result<std::time::Duration> {
        super::windows_archive_io_worker::run(operation, controls, handler)
    }
    fn open_archive_source(
        &self,
        path: &std::path::Path,
        allow_changes: bool,
    ) -> std::io::Result<std::fs::File> {
        super::windows_archive_source::open(path, allow_changes)
    }
    fn file_identity(&self, file: &std::fs::File) -> std::io::Result<super::FileIdentity> {
        super::windows_archive_source::identity(file)
    }
    fn retained_file_path(
        &self,
        file: &std::fs::File,
        fallback: &std::path::Path,
    ) -> std::io::Result<std::path::PathBuf> {
        super::windows_final_path::of_handle(file, fallback)
    }
    fn canonical_path(&self, path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
        super::windows_final_path::canonicalize(path)
    }
    fn system_executable(
        &self,
        executable: super::SystemExecutable,
    ) -> std::io::Result<std::path::PathBuf> {
        super::windows_executables::resolve(executable)
    }
    fn hold_archive_directory(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        super::windows_archive_security::hold_directory(path)
    }
    fn hold_operation_directory(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        super::windows_archive_security::hold_operation_directory(path)
    }
    fn hold_resolved_operation_directory(
        &self,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        super::windows_file_moves::hold_parent(path)
    }
    fn ensure_operation_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<(std::fs::File, bool)> {
        super::windows_file_moves::ensure_directory(parent, path)
    }
    fn track_operation_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        super::windows_file_moves::track_directory(parent, path)
    }
    fn create_journal_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        hidden: bool,
    ) -> std::io::Result<std::fs::File> {
        super::windows_file_moves::create_journal_directory(parent, path, hidden)
    }
    fn restore_journal_directory(
        &self,
        directory: &std::fs::File,
        _path: &std::path::Path,
        permissions: std::fs::Permissions,
        hidden: bool,
    ) -> std::io::Result<()> {
        super::windows_file_moves::restore_journal_directory(directory, permissions, hidden)
    }
    fn remove_empty_operation_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        expected: super::FileIdentity,
    ) -> std::io::Result<()> {
        super::windows_file_moves::remove_empty_directory(parent, path, expected)
    }
    fn open_operation_file(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        read_contents: bool,
    ) -> std::io::Result<std::fs::File> {
        super::windows_file_moves::open_relative(parent, path, read_contents)
    }
    fn track_source_item(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        super::windows_source_selection::track(parent, path)
    }
    fn open_source_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        super::windows_source_selection::open(parent, path, true)
    }
    fn open_copy_source(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        super::windows_source_selection::open(parent, path, false)
    }
    fn enumerate_source_directory(
        &self,
        directory: &std::fs::File,
        visitor: &mut dyn FnMut(std::ffi::OsString) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        super::windows_file_tree::enumerate(directory, visitor)
    }
    fn open_copied_file(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        super::windows_file_moves::open_copied_relative(parent, path)
    }
    fn open_copied_output(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        super::windows_file_moves::open_output_relative(parent, path)
    }
    fn verify_created_child(
        &self,
        parent: &std::fs::File,
        file: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()> {
        super::windows_file_copy::verify_child(parent, file, path)
    }
    fn copy_writer_verifies(&self, writer: &std::fs::File) -> bool {
        super::windows_file_copy::writer_verifies(writer)
    }
    fn read_output_at(
        &self,
        file: &std::fs::File,
        buffer: &mut [u8],
        offset: u64,
    ) -> std::io::Result<usize> {
        super::windows_file_copy::read_at(file, buffer, offset)
    }
    fn open_rename_item(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        super::windows_file_moves::open_rename_relative(parent, path)
    }
    fn rename_operation_item(
        &self,
        file: &std::fs::File,
        _source: &std::path::Path,
        _source_parent: &std::fs::File,
        parent: &std::fs::File,
        destination: &std::path::Path,
    ) -> std::io::Result<()> {
        super::windows_file_moves::rename_relative(file, parent, destination, false)
    }
    fn remove_copied_file(
        &self,
        file: &std::fs::File,
        _path: &std::path::Path,
    ) -> std::io::Result<()> {
        super::windows_copy_staging::remove_output(file)
    }
    fn rename_operation_file(
        &self,
        file: &std::fs::File,
        _source: &std::path::Path,
        parent: &std::fs::File,
        destination: &std::path::Path,
        replace: bool,
    ) -> std::io::Result<()> {
        super::windows_file_moves::rename_relative(file, parent, destination, replace)
    }
    fn remove_operation_tree(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        workers: usize,
        checkpoint: &(dyn Fn() -> std::io::Result<()> + Sync),
    ) -> std::io::Result<()> {
        super::windows_file_tree::remove(parent, path, workers, checkpoint)
    }
    fn create_copy_staging(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<(std::fs::File, std::fs::File)> {
        super::windows_copy_staging::create(parent, path)
    }
    fn create_operation_output(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        super::windows_copy_staging::create_output(parent, path)
    }
    fn open_copy_staging(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        super::windows_copy_staging::open(path)
    }
    fn remove_copy_staging(
        &self,
        directory: &std::fs::File,
        pin: std::fs::File,
        _path: &std::path::Path,
    ) -> std::io::Result<()> {
        super::windows_copy_staging::remove(directory, pin)
    }
    fn lock_cache_file(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        super::windows_cache::lock_file(path)
    }
    fn read_cache_file(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        super::windows_cache::read_file(path)
    }
    fn write_preview_cache(
        &self,
        path: &std::path::Path,
        temporary: &std::path::Path,
        write: &mut dyn FnMut(&mut std::fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        super::windows_preview_cache::write(path, temporary, write)
    }
    fn open_cache_cleanup(
        &self,
        path: &std::path::Path,
        directory: bool,
    ) -> std::io::Result<std::fs::File> {
        super::windows_cache::open_cleanup(path, directory)
    }
    fn ensure_archive_directory(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        super::windows_archive_security::ensure_directory(path)
    }
    fn create_archive_file(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        super::windows_archive_security::create_file(path)
    }
    fn read_file_provenance(&self, path: &std::path::Path) -> std::io::Result<Option<Vec<u8>>> {
        super::windows_archive_security::read_provenance(path)
    }
    fn write_file_provenance(&self, path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
        super::windows_archive_security::write_provenance(path, data)
    }
    fn write_archive_output_provenance(
        &self,
        parent: &std::fs::File,
        file: &std::fs::File,
        path: &std::path::Path,
        data: &[u8],
    ) -> std::io::Result<()> {
        super::windows_archive_security::write_output_provenance(parent, file, path, data)
    }
    fn read_archive_output_provenance(
        &self,
        parent: &std::fs::File,
        file: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<Option<Vec<u8>>> {
        super::windows_archive_security::read_output_provenance(parent, file, path)
    }
    fn copy_file_with_progress(
        &self,
        source: &std::path::Path,
        destination: &std::path::Path,
        held_source: Option<&std::fs::File>,
        destination_parent: &std::fs::File,
        created: &mut dyn FnMut(&std::fs::File) -> std::io::Result<()>,
        progress: &mut dyn FnMut(u64) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        super::windows_file_copy::copy(
            source,
            destination,
            held_source,
            destination_parent,
            created,
            &mut |_, _, _| {},
            progress,
        )
    }
    fn copy_file_observed(
        &self,
        source: &std::path::Path,
        destination: &std::path::Path,
        held_source: Option<&std::fs::File>,
        destination_parent: &std::fs::File,
        created: &mut dyn FnMut(&std::fs::File) -> std::io::Result<()>,
        written: &mut dyn FnMut(&std::fs::File, u64, u64),
        progress: &mut dyn FnMut(u64) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        super::windows_file_copy::copy(
            source,
            destination,
            held_source,
            destination_parent,
            created,
            written,
            progress,
        )
    }
    fn open_file_for_move(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        super::windows_file_moves::open(path)
    }
    fn rename_open_file_exclusive(
        &self,
        file: &std::fs::File,
        _source: &std::path::Path,
        destination: &std::path::Path,
    ) -> std::io::Result<()> {
        super::windows_file_moves::rename(file, destination)
    }
    fn remove_open_file(
        &self,
        file: &std::fs::File,
        _path: &std::path::Path,
    ) -> std::io::Result<()> {
        super::windows_file_moves::remove(file)
    }
    fn remove_open_empty_directory(
        &self,
        directory: &std::fs::File,
        _path: &std::path::Path,
    ) -> std::io::Result<()> {
        let metadata = directory.metadata()?;
        if !metadata.is_dir() || self.file_attributes(&metadata, "").2 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Ordinary directory required",
            ));
        }
        super::windows_file_moves::remove(directory)
    }
    fn replace_open_file(
        &self,
        file: &std::fs::File,
        _source: &std::path::Path,
        destination: &std::path::Path,
    ) -> std::io::Result<()> {
        super::windows_file_moves::replace(file, destination)
    }
    fn list_trash_items(&self) -> Result<Vec<trash::TrashItem>, String> {
        super::windows_trash::list_items()
    }
    fn list_trash_entries(&self) -> Result<Option<Vec<crate::models::TrashEntry>>, String> {
        super::windows_trash::listing::list().map(Some)
    }
    fn stream_trash_entries(
        &self,
        emit: &mut dyn FnMut(Vec<crate::models::TrashEntry>) -> bool,
    ) -> Option<Result<(), String>> {
        Some(super::windows_trash::listing::stream(emit))
    }
    fn restore_trash_items(&self, items: Vec<trash::TrashItem>) -> Result<(), String> {
        super::windows_trash_restore::restore(items)
    }
    fn restore_trash_history(
        &self,
        items: Vec<trash::TrashItem>,
        journal: &[crate::models::transaction::HistoryDeletedItem],
    ) -> Result<(), String> {
        super::windows_trash_restore::restore_history(items, journal)
    }
    fn purge_trash_items(&self, items: Vec<trash::TrashItem>) -> Result<(), String> {
        let paths: Vec<_> = items
            .into_iter()
            .map(|item| std::path::PathBuf::from(item.id))
            .collect();
        super::windows_trash::purge::items(paths, &|batch| self.shell_delete(batch, false))
    }
    fn empty_trash(&self) -> Result<(), String> {
        self.purge_trash_items(self.list_trash_items()?)
    }
    fn bulk_expand_excluded(&self, path: &str, name: &str) -> bool {
        let system_root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from);
        let drive = system_root.and_then(|root| root.parent().map(|parent| parent.to_path_buf()));
        bulk_expand_excluded(path, name, drive.as_deref())
    }

    fn trash_original_path(&self, id: &std::path::Path) -> Option<std::path::PathBuf> {
        super::windows_trash::original_path(id)
    }

    fn trash_transfer_entries(
        &self,
        paths: &[std::path::PathBuf],
    ) -> Result<Vec<super::TrashTransferEntry>, String> {
        super::windows_trash::transfer_entries(paths)
    }
    fn detach_trash_metadata(
        &self,
        entry: &super::TrashTransferEntry,
    ) -> Result<Option<super::DetachedTrashMetadata>, String> {
        super::windows_trash::detach_metadata(entry)
    }

    fn launch_viewer_application(
        &self,
        application: &std::path::Path,
        path: &std::path::Path,
    ) -> std::io::Result<()> {
        let mut command = std::process::Command::new(application);
        command.arg(path);
        if let Some(parent) = path.parent() {
            command.current_dir(parent);
        }
        super::windows_process_launch::spawn(command).map(drop)
    }
    fn installed_viewer_applications(&self) -> Vec<std::path::PathBuf> {
        super::windows_viewer_applications::installed_viewer_applications()
    }
    fn shortcut_info(&self, path: &std::path::Path) -> Option<crate::models::ShortcutInfo> {
        super::windows_shortcuts::get_shortcut_info(path)
    }
    fn set_shortcut_info(
        &self,
        path: &str,
        info: &crate::models::ShortcutInfo,
    ) -> Result<(), String> {
        super::windows_shortcuts::set_shortcut_info(path, info)
    }
    fn quick_access(&self) -> &dyn super::QuickAccess {
        &super::windows_quick_access::WindowsQuickAccess
    }

    fn recycle_bin_usage(&self) -> Result<(u64, u64), String> {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDriveStringsW};
        use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};

        let mut total_size = 0u64;
        let mut total_items = 0u64;

        unsafe {
            let mut buffer = [0u16; 260];
            let len = GetLogicalDriveStringsW(Some(&mut buffer));
            if len > 0 {
                let drive_strings = String::from_utf16_lossy(&buffer[..len as usize]);
                for drive_path in drive_strings.split('\0').filter(|s| !s.is_empty()) {
                    let wide_path: Vec<u16> = drive_path
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    // Only the drives the settings list: fixed (3), without SUBST.
                    // A network drive has no bin here and can wait for its timeout.
                    if GetDriveTypeW(PCWSTR(wide_path.as_ptr())) != 3
                        || !super::windows_recycle_bin::available(std::path::Path::new(drive_path))
                    {
                        continue;
                    }

                    let mut info = SHQUERYRBINFO {
                        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
                        i64Size: 0,
                        i64NumItems: 0,
                    };

                    if SHQueryRecycleBinW(PCWSTR(wide_path.as_ptr()), &mut info).is_ok() {
                        total_size += info.i64Size as u64;
                        total_items += info.i64NumItems as u64;
                    }
                }
            }
        }

        Ok((total_size, total_items))
    }

    fn recycle_bin_config(
        &self,
        path: String,
    ) -> Result<crate::commands::ops::TrashSystemConfig, String> {
        read_recycle_bin_config(path).map_err(|error| error.to_string())
    }
    fn set_recycle_bin_config(
        &self,
        config: crate::commands::ops::TrashSystemConfig,
    ) -> Result<(), String> {
        write_recycle_bin_config(config).map_err(|error| error.to_string())
    }

    fn finish_process_shutdown(&self) -> Result<(), String> {
        shutdown_with(0)
    }

    fn install_disk_image_autoplay_handler(
        &self,
        window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        let raw_window_handle::RawWindowHandle::Win32(handle) = window else {
            return Ok(());
        };
        super::windows_disk_images::install_autoplay_handler(windows::Win32::Foundation::HWND(
            handle.hwnd.get() as *mut std::ffi::c_void,
        ))
    }
    fn volumes(&self) -> &dyn super::Volumes {
        &super::windows_volumes::WindowsVolumes
    }
    fn list_network_shares(&self, server: &str) -> Result<Vec<crate::models::FileEntry>, String> {
        if super::wsl_relative(server).is_some_and(|rest| rest.trim_matches('\\').is_empty()) {
            return Ok(super::windows_wsl::entries());
        }
        super::network::list_network_entries(Some(server.to_string()))
            .map_err(|error| error.to_string())
    }
    fn map_network_drive(
        &self,
        letter: String,
        path: String,
        reconnect: bool,
        username: Option<String>,
        password: Option<String>,
    ) -> Result<(), String> {
        super::network::map_network_drive(letter, path, reconnect, username, password)
    }
    fn disconnect_network_drive(
        &self,
        path: String,
        force: bool,
    ) -> Result<(), super::NetworkDisconnectError> {
        super::network::disconnect_network_drive(path, force)
    }

    fn pause_icon_cache_writes(&self) -> Box<dyn std::any::Any> {
        Box::new(super::icons::pause_cache_writes())
    }
    fn purge_icon_cache(&self) {
        super::icons::purge_icon_cache()
    }
    fn set_clipboard_text(&self, text: String) -> Result<(), crate::models::CommandError> {
        super::clipboard::set_clipboard_text(text)
    }
    fn file_icon_source(&self, path: &str, is_dir: bool, preserve_path: bool) -> String {
        super::windows_icon_source::source(path, is_dir, preserve_path)
    }

    fn set_hidden_attribute(&self, path: &std::path::Path, hidden: bool) -> Result<(), String> {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN,
            FILE_FLAGS_AND_ATTRIBUTES,
        };

        let wide_path = crate::utils::path_text::wide(path).map_err(|error| error.to_string())?;
        unsafe {
            let attributes = GetFileAttributesW(PCWSTR(wide_path.as_ptr()));
            if attributes == u32::MAX {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let attributes = if hidden {
                attributes | FILE_ATTRIBUTE_HIDDEN.0
            } else {
                attributes & !FILE_ATTRIBUTE_HIDDEN.0
            };
            SetFileAttributesW(
                PCWSTR(wide_path.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(attributes),
            )
            .map_err(|error| error.to_string())
        }
    }

    fn native_context_menu_items(
        &self,
        path: &[String],
        is_background: bool,
    ) -> Result<crate::models::NativeMenu, String> {
        let mut menu = super::windows_shell::menu_session::read(path, is_background)
            .map_err(|error| error.to_string())?;
        if is_background {
            super::windows_shell::new_menu::remove_new_submenu(&mut menu.items);
        }
        Ok(menu)
    }

    fn prefetch_native_context_menu(&self, path: &[String], is_background: bool) {
        super::windows_shell::menu_session::prefetch(path, is_background);
    }

    fn release_native_context_menu(&self) {
        super::windows_shell::menu_session::close();
    }

    fn native_context_submenu_items(
        &self,
        session: u64,
        lazy: u32,
    ) -> Result<Vec<crate::models::WinMenuItem>, String> {
        super::windows_shell::menu_session::submenu(session, lazy)
            .map_err(|error| error.to_string())
    }

    fn shell_new_templates(&self) -> std::io::Result<Vec<super::ShellNewTemplate>> {
        super::windows_new_registrations::templates()
    }

    fn execute_shell_new_command(
        &self,
        folder: &str,
        command: &super::ShellNewCommand,
    ) -> Result<(), String> {
        super::windows_shell::new_menu::execute(folder, command).map_err(|error| error.to_string())
    }

    fn create_shell_new_file(
        &self,
        folder: &std::path::Path,
        template: &super::ShellNewTemplate,
        names: &mut dyn Iterator<Item = String>,
    ) -> std::io::Result<std::path::PathBuf> {
        super::windows_new_registrations::create_file(folder, template, names)
    }

    fn execute_native_context_menu_item(
        &self,
        path: &[String],
        item: &crate::models::WinMenuItem,
        is_background: bool,
        session: u64,
    ) -> Result<(), String> {
        if is_background && item.is_folder_sharing_command {
            super::windows_shell::sharing::execute_folder_sharing_command(path, item)
        } else {
            super::windows_shell::menu_session::invoke(session, path, is_background, item)
        }
        .map_err(|error| error.to_string())
    }

    fn is_network_path(&self, path: &std::path::Path) -> bool {
        super::hardware::is_network_path(path)
    }
    /// WNet lists a server's shares in one call that waits on the server and cannot be
    /// cancelled: a server listing gives up after 30 seconds, as a GVfs share does.
    fn listing_limit(&self, path: &std::path::Path) -> Option<std::time::Duration> {
        crate::commands::io::is_network_server(&path.to_string_lossy())
            .then_some(std::time::Duration::from_secs(30))
    }
    fn has_recycle_bin(&self, path: &std::path::Path) -> bool {
        super::windows_recycle_bin::available(path)
    }
    fn volume_is_read_only(&self, root: &std::path::Path) -> bool {
        super::windows_drives::volume_is_read_only(root)
    }
    fn folder_denies_writes(&self, path: &std::path::Path) -> bool {
        super::windows_write_access::denies_writes(path)
    }
    fn denied_subfolders(&self, folder: &std::path::Path, subfolders: Vec<String>) -> Vec<String> {
        super::windows_write_access::denied_subfolders(folder, subfolders)
    }

    fn list_network_vicinity(&self) -> Result<Vec<crate::models::FileEntry>, String> {
        super::network::list_network_vicinity().map_err(|error| error.to_string())
    }

    fn shell_delete(&self, paths: &[std::path::PathBuf], recycle: bool) -> Result<(), String> {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Shell::{SHFileOperationW, FO_DELETE, SHFILEOPSTRUCTW};
        if paths.is_empty() {
            return Ok(());
        }
        let buffer = super::windows_shell_delete::source_buffer(paths)?;
        // Explicitly honor the per-volume setting even when the caller requests undo.
        // One registry read per volume root, however many paths of a batch share it.
        let roots =
            std::cell::RefCell::new(std::collections::HashMap::<std::path::PathBuf, bool>::new());
        let immediate = |path: &std::path::PathBuf| {
            path.ancestors().last().is_some_and(|root| {
                *roots
                    .borrow_mut()
                    .entry(root.to_path_buf())
                    .or_insert_with(|| {
                        read_recycle_bin_config(root.to_string_lossy().into_owned())
                            .ok()
                            .is_some_and(|config| config.nuke_on_delete)
                    })
            })
        };
        if recycle && paths.len() > 1 {
            let (permanent, recyclable): (Vec<_>, Vec<_>) =
                paths.iter().cloned().partition(immediate);
            if !permanent.is_empty() {
                self.shell_delete(&permanent, false)?;
                if !recyclable.is_empty() {
                    self.shell_delete(&recyclable, true)?;
                }
                return Ok(());
            }
        }
        let recycle = recycle && !paths.first().is_some_and(immediate);
        let flags = super::windows_shell_delete::operation_flags(recycle);
        let mut operation = SHFILEOPSTRUCTW {
            hwnd: HWND(std::ptr::null_mut()),
            wFunc: FO_DELETE,
            pFrom: PCWSTR(buffer.as_ptr()),
            pTo: PCWSTR::null(),
            fFlags: flags,
            fAnyOperationsAborted: Default::default(),
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: PCWSTR::null(),
        };
        unsafe {
            let code = SHFileOperationW(&mut operation);
            if code != 0 {
                if recycle && (code == 0x4C7 || code == 0x80070005u32 as i32) {
                    return Err(
                        "TrashFull: Operation cancelled or requires administrator rights"
                            .to_string(),
                    );
                }
                return Err(format!(
                    "Windows Shell error (0x{code:X}) while deleting files"
                ));
            }
            if operation.fAnyOperationsAborted.as_bool() {
                return Err("Deletion was aborted".to_string());
            }
        }
        Ok(())
    }

    fn shell_delete_tracked(
        &self,
        path: &std::path::Path,
        proof: Option<crate::models::transaction::HistoryFileIdentity>,
    ) -> super::ShellDeleteOutcome {
        let immediate = path
            .ancestors()
            .last()
            .and_then(|root| read_recycle_bin_config(root.to_string_lossy().into_owned()).ok())
            .is_some_and(|config| config.nuke_on_delete);
        super::windows_shell_delete_tracked::run(path, !immediate, proof)
    }
    fn shell_delete_tracked_controlled(
        &self,
        path: &std::path::Path,
        proof: Option<crate::models::transaction::HistoryFileIdentity>,
        control: super::ShellDeleteControl,
    ) -> super::ShellDeleteOutcome {
        let immediate = path
            .ancestors()
            .last()
            .and_then(|root| read_recycle_bin_config(root.to_string_lossy().into_owned()).ok())
            .is_some_and(|config| config.nuke_on_delete);
        super::windows_shell_delete_tracked::run_controlled(path, !immediate, proof, Some(control))
    }
    fn shell_delete_files_tracked(
        &self,
        files: &[(
            std::path::PathBuf,
            crate::models::transaction::HistoryFileIdentity,
        )],
        control: super::ShellDeleteControl,
    ) -> Vec<super::ShellDeleteOutcome> {
        let mut policies = std::collections::HashMap::new();
        let mut results = Vec::with_capacity(files.len());
        let mut pending = Vec::new();
        let mut policy = None;
        for (path, proof) in files {
            let root = path
                .ancestors()
                .last()
                .unwrap_or(path)
                .to_string_lossy()
                .into_owned();
            let recycle = *policies.entry(root.clone()).or_insert_with(|| {
                !read_recycle_bin_config(root).is_ok_and(|config| config.nuke_on_delete)
            });
            if policy.is_some_and(|previous| previous != recycle) {
                results.extend(super::windows_shell_delete_tracked::run_files(
                    std::mem::take(&mut pending),
                    control.clone(),
                ));
            }
            policy = Some(recycle);
            pending.push((path.clone(), recycle, *proof));
        }
        if !pending.is_empty() {
            results.extend(super::windows_shell_delete_tracked::run_files(
                pending, control,
            ));
        }
        results
    }

    fn run_preview_worker(&self, mode: &str, path: &std::path::Path) -> std::io::Result<Vec<u8>> {
        super::windows_preview_worker::run(mode, path)
    }

    fn list_archive_directory(
        &self,
        path: &std::path::Path,
        secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
        internal: &str,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> Result<Vec<crate::models::FileEntry>, crate::models::CommandError> {
        super::windows_archive_worker::run(path, secret, internal, checkpoint)
    }
    fn index_archive_contents(
        &self,
        path: &std::path::Path,
        secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> Result<Vec<crate::models::FileEntry>, crate::models::CommandError> {
        super::windows_archive_worker::index(path, secret, checkpoint)
    }
    fn verify_archive_password(
        &self,
        path: &std::path::Path,
        secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    ) -> Result<(), crate::models::CommandError> {
        super::windows_archive_worker::verify(path, secret)
    }

    fn initialize_preview_worker(&self) -> std::io::Result<()> {
        super::windows_preview_worker::initialize()
    }

    fn set_thread_priority(&self, priority: ThreadPriority) {
        use windows::Win32::Foundation::{
            ERROR_SUCCESS, ERROR_THREAD_MODE_ALREADY_BACKGROUND, ERROR_THREAD_MODE_NOT_BACKGROUND,
        };
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
            THREAD_MODE_BACKGROUND_END, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_NORMAL,
        };
        // Each transition is absolute: leave or enter background mode, then set
        // the base priority, so Normal never inherits an earlier High.
        let set = |value, tolerated: windows::Win32::Foundation::WIN32_ERROR| {
            if let Err(error) = unsafe { SetThreadPriority(GetCurrentThread(), value) } {
                if error.code() != tolerated.to_hresult() {
                    log::warn!(
                        "Cannot set thread priority {priority:?} ({}): {error}",
                        value.0
                    );
                }
            }
        };
        match priority {
            ThreadPriority::Background => {
                set(THREAD_PRIORITY_NORMAL, ERROR_SUCCESS);
                set(
                    THREAD_MODE_BACKGROUND_BEGIN,
                    ERROR_THREAD_MODE_ALREADY_BACKGROUND,
                );
            }
            ThreadPriority::Normal | ThreadPriority::High => {
                set(THREAD_MODE_BACKGROUND_END, ERROR_THREAD_MODE_NOT_BACKGROUND);
                set(
                    if priority == ThreadPriority::High {
                        THREAD_PRIORITY_HIGHEST
                    } else {
                        THREAD_PRIORITY_NORMAL
                    },
                    ERROR_SUCCESS,
                );
            }
        }
    }

    fn file_attributes(&self, metadata: &std::fs::Metadata, name: &str) -> (bool, bool, bool) {
        use std::os::windows::fs::MetadataExt;
        let attrs = metadata.file_attributes();
        (
            (attrs & 0x2) != 0 || name.starts_with('.'),
            (attrs & 0x4) != 0,
            (attrs & 0x400) != 0,
        )
    }

    fn has_system_file_attribute(&self) -> bool {
        true
    }

    fn file_clipboard(&self) -> &dyn super::FileClipboard {
        &super::windows_file_clipboard::WindowsFileClipboard
    }

    fn regional_locale(&self) -> Option<String> {
        let mut buffer = [0u16; 85];
        let length =
            unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buffer) };
        (length > 0).then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
    }
    fn calendar_timezone_signature(&self) -> Option<String> {
        use windows::Win32::System::Time::{
            GetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION, TIME_ZONE_ID_INVALID,
        };
        let mut info = DYNAMIC_TIME_ZONE_INFORMATION::default();
        if unsafe { GetDynamicTimeZoneInformation(&mut info) } == TIME_ZONE_ID_INVALID {
            return None;
        }
        let key = String::from_utf16_lossy(&info.TimeZoneKeyName);
        Some(format!(
            "{}:{}:{}:{}:{:?}:{:?}:{}",
            key.trim_end_matches('\0'),
            info.Bias,
            info.StandardBias,
            info.DaylightBias,
            info.StandardDate,
            info.DaylightDate,
            info.DynamicDaylightTimeDisabled
        ))
    }

    fn interface_locale(&self) -> Option<String> {
        use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
        let mut buffer = [0u16; 85];
        let length = unsafe {
            LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), Some(&mut buffer), 0)
        };
        (length > 0).then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
    }

    fn open_item(&self, path: &str) -> Result<(), String> {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        if path.starts_with("::{") || path.starts_with('?') {
            // Network-device Shell extensions require COM on this worker.
            let _com = ComApartment::sta().map_err(|error| error.to_string())?;
            let result = unsafe {
                let wide = HSTRING::from(path);
                let res = ShellExecuteW(
                    None,
                    PCWSTR::null(),
                    PCWSTR(wide.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
                if res.0 as usize <= 32 {
                    Err(format!(
                        "ShellExecuteW failed avec le code {}",
                        res.0 as usize
                    ))
                } else {
                    Ok(())
                }
            };
            result?;
        } else {
            let mut command = std::process::Command::new(
                self.system_executable(super::SystemExecutable::Explorer)
                    .map_err(|error| error.to_string())?,
            );
            super::windows_process_launch::explorer_path_argument(&mut command, path)
                .map_err(|e| e.to_string())?;
            super::windows_process_launch::spawn(command).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn shell_item_friendly_name(&self, path: &str) -> Result<Option<String>, String> {
        super::windows_shell_properties::friendly_name(path)
    }

    fn show_selection_properties(&self, paths: &[String]) -> Result<(), String> {
        if let [path] = paths {
            self.show_properties_dialog(path);
            return Ok(());
        }
        let paths = paths.to_vec();
        // The caller waits for the opening only: the sheet keeps its own thread.
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("oxyde-shell-properties".into())
            .spawn(move || {
                let opened = sender.clone();
                let result =
                    super::windows_shell_selection::show_properties(&paths, move |result| {
                        let _ = opened.send(
                            result
                                .as_ref()
                                .map(|_| ())
                                .map_err(|error| error.to_string()),
                        );
                    });
                let _ = sender.send(result.map_err(|error| error.to_string()));
            })
            .map_err(|error| error.to_string())?;
        receiver
            .recv()
            .map_err(|_| "Shell properties thread failed".to_string())?
    }

    fn show_properties_dialog(&self, path: &str) {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::UI::Shell::{
            ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW,
        };
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        // Map virtual paths to their real Windows Shell equivalents.
        // trash://              → Recycle Bin CLSID
        // __network_vincinity__ → open "Réseau et Internet" in Windows Settings
        if path == "__network_vincinity__" {
            std::thread::spawn(|| {
                let Ok(explorer) =
                    super::platform().system_executable(super::SystemExecutable::Explorer)
                else {
                    return;
                };
                let mut command = std::process::Command::new(explorer);
                command.arg("ms-settings:network");
                let _ = super::windows_process_launch::spawn(command);
            });
            return;
        }

        let normalized = if path == "trash://" {
            "::{645FF040-5081-101B-9F08-00AA002F954E}".to_string()
        } else {
            let mut s = path.replace('/', "\\");
            if s.len() == 2 && s.ends_with(':') {
                s.push('\\');
            }
            s
        };

        std::thread::spawn(move || {
            let Ok(wide_path) = crate::utils::path_text::hstring(&normalized) else {
                log::warn!("Properties of an unrepresentable path");
                return;
            };
            let verb = HSTRING::from("properties");

            let mut info = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_INVOKEIDLIST,
                lpVerb: PCWSTR(verb.as_ptr()),
                lpFile: PCWSTR(wide_path.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };

            // The Shell's handlers need COM, and this thread ends right after the call.
            let _apartment = super::windows_com::ComApartment::sta_or_existing();
            info.fMask |= windows::Win32::UI::Shell::SEE_MASK_NOASYNC;
            if let Err(error) = unsafe { ShellExecuteExW(&mut info) } {
                log::warn!("Cannot show the properties of {normalized}: {error}");
            }
        });
    }

    fn install_pointer_capture(
        &self,
        window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        let raw_window_handle::RawWindowHandle::Win32(handle) = window else {
            return Ok(());
        };
        super::windows_pointer::install(windows::Win32::Foundation::HWND(
            handle.hwnd.get() as *mut std::ffi::c_void
        ))
    }

    fn install_file_drop_target(
        &self,
        window: raw_window_handle::RawWindowHandle,
        callback: Box<dyn Fn(super::NativeFileDrop) -> super::FileDropEffect>,
    ) -> Result<(), String> {
        super::windows_file_drag::install_target(window, callback)
    }

    fn read_file_drag_items(&self, paths: &[String]) -> super::FileDragItems {
        super::windows_file_drag::read_items(paths)
    }

    fn queue_file_drag(
        &self,
        window: raw_window_handle::RawWindowHandle,
        paths: Vec<String>,
        items: super::FileDragItems,
        secondary: bool,
        callback: Box<dyn FnMut(super::FileDragFeedback)>,
    ) -> Result<(), String> {
        super::windows_file_drag::queue(window, paths, items, secondary, callback)
    }

    fn place_drag_window(
        &self,
        window: raw_window_handle::RawWindowHandle,
        size: [f32; 2],
        inset: f32,
        scale: f32,
        native: bool,
        grip: Option<[f32; 2]>,
    ) -> Result<(), String> {
        super::windows_file_drag::place_ghost(window, size, inset, scale, native, grip)
    }

    fn file_drag_pointer_outside(&self, window: raw_window_handle::RawWindowHandle) -> bool {
        super::windows_file_drag::pointer_outside(window)
    }

    fn dismiss_drag_window(
        &self,
        window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        super::windows_file_drag::dismiss_ghost(window)
    }

    fn raise_window(&self, window: raw_window_handle::RawWindowHandle) -> Result<(), String> {
        let raw_window_handle::RawWindowHandle::Win32(window) = window else {
            return Err("Raising a window requires a Win32 handle".into());
        };
        use windows::Win32::Foundation::HWND;
        super::windows_window_owner::raise(HWND(window.hwnd.get() as *mut _))
    }

    fn hide_drag_window(&self, window: raw_window_handle::RawWindowHandle) -> Result<(), String> {
        super::windows_file_drag::hide_ghost(window)
    }

    fn return_foreground(&self, parent: &super::FileChooserParent) {
        let super::FileChooserParent::Windows(owner) = *parent else {
            return;
        };
        use windows::Win32::Foundation::HWND;
        super::windows_window_owner::return_foreground(HWND(owner as *mut _));
    }

    fn set_window_owner(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        let (
            raw_window_handle::RawWindowHandle::Win32(window),
            raw_window_handle::RawWindowHandle::Win32(owner),
        ) = (window, owner)
        else {
            return Err("Window ownership requires Win32 handles".into());
        };
        use windows::Win32::Foundation::HWND;
        super::windows_window_owner::set_owner(
            HWND(window.hwnd.get() as *mut _),
            HWND(owner.hwnd.get() as *mut _),
        )
    }

    fn configure_hover_window(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        self.set_window_owner(window, owner)?;
        super::windows_hover_window::configure(window)
    }

    fn place_hover_window(
        &self,
        window: raw_window_handle::RawWindowHandle,
        size: Option<(f32, f32, f32)>,
        scale: f32,
    ) -> Result<(), String> {
        super::windows_hover_window::place(window, size, scale)
    }

    fn ready_hover_window(&self, window: raw_window_handle::RawWindowHandle) -> Result<(), String> {
        super::windows_hover_window::ready(window)
    }

    fn set_popup_anchor(
        &self,
        window: raw_window_handle::RawWindowHandle,
        bounds: Option<(f32, f32, f32, f32)>,
        open_left: bool,
        beside: bool,
        above: bool,
    ) -> Result<(), String> {
        super::windows_hover_window::set_anchor_with(window, bounds, open_left, beside, above)
    }

    fn configure_fixed_dialog(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        super::windows_fixed_dialog::configure(window, owner)
    }

    fn follow_fixed_dialog_owner(
        &self,
        owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        super::windows_fixed_dialog::follow_owner(owner)
    }

    fn configure_menu_window(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
        coordinate_owner: raw_window_handle::RawWindowHandle,
        interactive: bool,
    ) -> Result<(), String> {
        self.set_window_owner(window, owner)?;
        super::windows_hover_window::configure_menu(window, owner, coordinate_owner, interactive)?;
        self.install_pointer_capture(window)
    }
    fn popup_point_to_owner(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
        point: (f32, f32),
    ) -> Result<(f32, f32), String> {
        super::windows_hover_window::point_to_owner(window, owner, point)
    }
    fn popup_family_active(&self, owner: raw_window_handle::RawWindowHandle) -> bool {
        super::windows_hover_window::family_active(owner)
    }
    fn popup_work_area_size(
        &self,
        window: raw_window_handle::RawWindowHandle,
    ) -> Result<(f32, f32), String> {
        super::windows_hover_window::work_area_size(window)
    }

    fn set_application_icon(&self, window: raw_window_handle::RawWindowHandle, icon_bytes: &[u8]) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateIconFromResourceEx, SendMessageW, ICON_BIG, ICON_SMALL, LR_DEFAULTSIZE,
            WM_SETICON,
        };

        unsafe {
            let raw_window_handle::RawWindowHandle::Win32(handle) = window else {
                return;
            };
            let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
            let hicon = CreateIconFromResourceEx(
                icon_bytes,
                true,       // fIcon: true for icon, false for cursor
                0x00030000, // dwVersion: standard value for icons
                0,
                0, // width/height: use default
                LR_DEFAULTSIZE,
            );
            if let Ok(icon) = hicon {
                if !hwnd.is_invalid() {
                    // The icons this function made earlier are destroyed once replaced.
                    static MADE: std::sync::Mutex<Vec<isize>> = std::sync::Mutex::new(Vec::new());
                    let mut made = MADE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    for size in [ICON_BIG, ICON_SMALL] {
                        let previous = SendMessageW(
                            hwnd,
                            WM_SETICON,
                            Some(WPARAM(size as usize)),
                            Some(LPARAM(icon.0 as isize)),
                        )
                        .0;
                        if previous != 0 && previous != icon.0 as isize {
                            if let Some(position) = made.iter().position(|known| *known == previous)
                            {
                                made.swap_remove(position);
                                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(
                                    windows::Win32::UI::WindowsAndMessaging::HICON(
                                        previous as *mut std::ffi::c_void,
                                    ),
                                );
                            }
                        }
                    }
                    made.push(icon.0 as isize);
                } else {
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(icon);
                }
            }
        }
    }
}

mod recycle_settings {
    use crate::commands::ops::TrashSystemConfig;
    use crate::models::CommandError;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE,
        REG_DWORD,
    };
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_FLUSH};
    pub(super) fn read_recycle_bin_config(
        drive_path: String,
    ) -> Result<TrashSystemConfig, CommandError> {
        let wide_drive: Vec<u16> = drive_path
            .replace('/', "\\")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut max_size_mb = 0u64;
        let mut nuke_on_delete = false;

        unsafe {
            let mut volume_name = [0u16; 50];
            if GetVolumeNameForVolumeMountPointW(PCWSTR(wide_drive.as_ptr()), &mut volume_name)
                .is_ok()
            {
                let vol_string = String::from_utf16_lossy(&volume_name);
                let vol_trimmed = vol_string.trim_matches(char::from(0));
                if let Some(start) = vol_trimmed.find("Volume{") {
                    let guid_part = &vol_trimmed[start + 6..];
                    if let Some(end) = guid_part.find('}') {
                        let guid_str = &guid_part[..=end];
                        let key_path = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\BitBucket\\Volume\\{}", guid_str);
                        let wide_key: Vec<u16> =
                            key_path.encode_utf16().chain(std::iter::once(0)).collect();

                        let mut hkey = windows::Win32::System::Registry::HKEY::default();
                        if RegOpenKeyExW(
                            HKEY_CURRENT_USER,
                            PCWSTR(wide_key.as_ptr()),
                            Some(0),
                            KEY_READ,
                            &mut hkey,
                        )
                        .0 == 0
                        {
                            // A value is taken only as a DWORD that fits the buffer: it may be written as
                            // a QWORD or a string, and a size left by one read must not bound the next.
                            let read_dword = |name: &str| -> Option<u32> {
                                let wide: Vec<u16> =
                                    name.encode_utf16().chain(std::iter::once(0)).collect();
                                let mut data = 0u32;
                                let mut data_size = std::mem::size_of::<u32>() as u32;
                                let mut key_type =
                                    windows::Win32::System::Registry::REG_VALUE_TYPE::default();
                                let status = RegQueryValueExW(
                                    hkey,
                                    PCWSTR(wide.as_ptr()),
                                    None,
                                    Some(&mut key_type as *mut _),
                                    Some(&mut data as *mut _ as *mut u8),
                                    Some(&mut data_size as *mut _),
                                );
                                (status.0 == 0
                                    && key_type == windows::Win32::System::Registry::REG_DWORD
                                    && data_size == std::mem::size_of::<u32>() as u32)
                                    .then_some(data)
                            };
                            if let Some(capacity) = read_dword("MaxCapacity") {
                                max_size_mb = capacity as u64;
                            }
                            if let Some(nuke) = read_dword("NukeOnDelete") {
                                nuke_on_delete = nuke == 1;
                            }
                            let _ = windows::Win32::System::Registry::RegCloseKey(hkey);
                        }
                    }
                }
            }
        }

        // The « Do not move deleted files to the Recycle Bin » policy wins over every volume
        // setting, from HKLM or HKCU: Windows then deletes instead of recycling.
        let forced_by_policy = recycling_forbidden_by_policy();

        Ok(TrashSystemConfig {
            drive_path,
            max_size_mb,
            nuke_on_delete: nuke_on_delete || forced_by_policy,
            forced_by_policy,
        })
    }

    /// Read at each call: `SHRestricted` keeps the first answer for the life of the process,
    /// so a policy removed while Oxyde runs went on deleting permanently everywhere.
    fn recycling_forbidden_by_policy() -> bool {
        use windows::Win32::System::Registry::{
            RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD,
        };
        let key: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let name: Vec<u16> = "NoRecycleFiles".encode_utf16().chain(Some(0)).collect();
        [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
            .into_iter()
            .any(|root| {
                let mut value = 0u32;
                let mut size = std::mem::size_of::<u32>() as u32;
                let status = unsafe {
                    RegGetValueW(
                        root,
                        PCWSTR(key.as_ptr()),
                        PCWSTR(name.as_ptr()),
                        RRF_RT_REG_DWORD,
                        None,
                        Some(&mut value as *mut u32 as *mut _),
                        Some(&mut size),
                    )
                };
                status.0 == 0 && value != 0
            })
    }

    pub(super) fn write_recycle_bin_config(config: TrashSystemConfig) -> Result<(), CommandError> {
        use windows::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, REG_OPTION_NON_VOLATILE,
        };
        let fail = |error: windows::core::Error| CommandError::SystemError(error.to_string());
        let capacity = u32::try_from(config.max_size_mb)
            .map_err(|_| CommandError::SystemError("Capacity exceeds Windows limit".into()))?;
        let drive: Vec<u16> = config
            .drive_path
            .replace('/', "\\")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        unsafe {
            let mut volume = [0u16; 50];
            GetVolumeNameForVolumeMountPointW(PCWSTR(drive.as_ptr()), &mut volume).map_err(fail)?;
            let volume = String::from_utf16_lossy(&volume);
            let start = volume
                .find("Volume{")
                .ok_or_else(|| CommandError::SystemError("Invalid volume identifier".into()))?
                + 6;
            let end = volume[start..]
                .find('}')
                .ok_or_else(|| CommandError::SystemError("Invalid volume identifier".into()))?
                + start;
            let key = format!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{}",
                &volume[start..=end]
            );
            let key: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
            let mut handle = windows::Win32::System::Registry::HKEY::default();
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut handle,
                None,
            )
            .ok()
            .map_err(fail)?;
            let result: Result<(), CommandError> = (|| {
                // Under the policy, the volume's own choice is kept for when it is lifted.
                let nuke = (!config.forced_by_policy)
                    .then_some(("NukeOnDelete", u32::from(config.nuke_on_delete)));
                for (name, value) in std::iter::once(("MaxCapacity", capacity)).chain(nuke) {
                    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
                    RegSetValueExW(
                        handle,
                        PCWSTR(name.as_ptr()),
                        Some(0),
                        REG_DWORD,
                        Some(&value.to_le_bytes()),
                    )
                    .ok()
                    .map_err(fail)?;
                }
                Ok(())
            })();
            let _ = RegCloseKey(handle);
            result?;
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_FLUSH, None, None);
        }
        Ok(())
    }

    #[cfg(test)]
    #[path = "tests/paths.rs"]
    mod tests;
}
use recycle_settings::{read_recycle_bin_config, write_recycle_bin_config};

#[cfg(test)]
mod deletion_history_tests {
    use super::*;
    use crate::models::{HistoryManager, Transaction, TransactionDetails, TransactionType};
    use std::path::PathBuf;

    struct Fixture {
        root: tempfile::TempDir,
        paths: Vec<PathBuf>,
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let drive = root.path().ancestors().last().unwrap();
            let config = read_recycle_bin_config(drive.to_string_lossy().into_owned()).unwrap();
            assert!(!config.nuke_on_delete, "test volume must recycle files");
            Self {
                root,
                paths: Vec::new(),
            }
        }

        fn verify_cycle(&self, verify: impl Fn()) {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let history = HistoryManager::new();
            WindowsPlatform::new()
                .shell_delete(&self.paths, true)
                .unwrap();
            assert!(self.paths.iter().all(|path| !path.exists()));
            history.push(Transaction::new(
                TransactionType::Delete,
                TransactionDetails {
                    deleted_items: None,
                    created_links: None,
                    moved_links: None,
                    directory_attributes: None,
                    renamed_dirs: None,
                    renamed_item_identity: None,
                    moved_directory_identities: None,
                    new_folder_identity: None,
                    moved_file_identities: None,
                    copied_directory_identities: None,
                    copied_file_identities: None,
                    paths: self
                        .paths
                        .iter()
                        .map(|path| path.to_string_lossy().into_owned())
                        .collect(),
                    target_dir: None,
                    old_path: None,
                    new_path: None,
                    created_files: None,
                    created_dirs: None,
                    overwritten_files: None,
                    moved_files: None,
                    trash_metadata_backups: None,
                    moved_dirs: None,
                    copied_files: None,
                    copied_file_hashes: None,
                },
            ));
            runtime.block_on(async {
                crate::commands::ops::undo_last_action(&history)
                    .await
                    .unwrap();
                verify();
                assert_eq!(history.get_state().redo_stack.len(), 1);
                crate::commands::ops::redo_last_action(&history)
                    .await
                    .unwrap();
                assert!(self.paths.iter().all(|path| !path.exists()));
                assert_eq!(history.get_state().undo_stack.len(), 1);
                crate::commands::ops::undo_last_action(&history)
                    .await
                    .unwrap();
                verify();
            });
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let Ok(entries) = crate::commands::ops::list_trash() else {
                return;
            };
            let ids: Vec<_> = entries
                .into_iter()
                .filter(|entry| self.paths.contains(&PathBuf::from(&entry.original_path)))
                .map(|entry| entry.path)
                .collect();
            if !ids.is_empty() {
                let result = std::thread::spawn(move || {
                    tokio::runtime::Runtime::new()
                        .unwrap()
                        .block_on(crate::commands::ops::restore_items(ids))
                })
                .join();
                assert!(
                    matches!(result, Ok(Ok(_))),
                    "generated fixture cleanup failed: {result:?}"
                );
            }
        }
    }

    #[test]
    #[ignore = "recycles/restores a generated sparse file larger than the former 4 GiB limit"]
    fn native_delete_redo_above_old_size_limit() {
        use std::io::{Read, Seek, SeekFrom, Write};
        use std::os::windows::io::AsRawHandle;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Ioctl::FSCTL_SET_SPARSE;
        use windows::Win32::System::IO::DeviceIoControl;
        use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};

        let mut fixture = Fixture::new();
        let size = 4 * 1024 * 1024 * 1024 + 1_u64;
        let drive = fixture.root.path().ancestors().last().unwrap();
        let config = read_recycle_bin_config(drive.to_string_lossy().into_owned()).unwrap();
        let wide: Vec<u16> = drive
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut usage = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            SHQueryRecycleBinW(PCWSTR(wide.as_ptr()), &mut usage).unwrap();
        }
        // Leave ample headroom so this generated fixture cannot evict existing entries.
        assert!(
            config.max_size_mb * 1024 * 1024 > usage.i64Size.max(0) as u64 + 2 * size,
            "test volume must have more than 8 GiB of Recycle Bin headroom"
        );
        let path = fixture
            .root
            .path()
            .join("Fichier école supérieur à 4 Gio.bin");
        fixture.paths.push(path.clone());
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        unsafe {
            let mut returned = 0;
            DeviceIoControl(
                HANDLE(file.as_raw_handle()),
                FSCTL_SET_SPARSE,
                None,
                0,
                None,
                0,
                Some(&mut returned),
                None,
            )
            .unwrap();
        }
        file.set_len(size).unwrap();
        file.write_all(b"start").unwrap();
        file.seek(SeekFrom::End(-3)).unwrap();
        file.write_all(b"end").unwrap();
        drop(file);
        fixture.verify_cycle(|| {
            let mut file = std::fs::File::open(&path).unwrap();
            assert_eq!(file.metadata().unwrap().len(), size);
            let mut start = [0; 5];
            file.read_exact(&mut start).unwrap();
            assert_eq!(&start, b"start");
            file.seek(SeekFrom::End(-3)).unwrap();
            let mut end = [0; 3];
            file.read_exact(&mut end).unwrap();
            assert_eq!(&end, b"end");
        });
    }

    #[test]
    #[ignore = "recycles/restores only 1001 generated files to exercise the former item limit"]
    fn native_delete_redo_above_old_item_limit() {
        let mut fixture = Fixture::new();
        for index in 0..1001 {
            let path = fixture
                .root
                .path()
                .join(format!("Fichier école {index}.txt"));
            std::fs::write(&path, index.to_string()).unwrap();
            fixture.paths.push(path);
        }
        fixture.verify_cycle(|| {
            for (index, path) in fixture.paths.iter().enumerate() {
                assert_eq!(std::fs::read_to_string(path).unwrap(), index.to_string());
            }
        });
    }
}

fn bulk_expand_excluded(
    path: &str,
    name: &str,
    system_drive_root: Option<&std::path::Path>,
) -> bool {
    let name = name.to_ascii_lowercase();
    if matches!(name.as_str(), "$recycle.bin" | "system volume information") {
        return true;
    }
    // Kernel pseudo-files, and the Windows drives under /mnt.
    if super::wsl_relative(path)
        .is_some_and(|rest| rest.split('\\').filter(|part| !part.is_empty()).count() == 2)
        && matches!(name.as_str(), "proc" | "sys" | "dev" | "run" | "mnt")
    {
        return true;
    }

    // Avoid recursively opening OS-managed branches on the Windows system drive.
    let Some(system_drive_root) = system_drive_root else {
        return false;
    };
    let Some(parent) = std::path::Path::new(path).parent() else {
        return false;
    };
    if !parent
        .as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case(&system_drive_root.as_os_str().to_string_lossy())
    {
        return false;
    }
    matches!(
        name.as_str(),
        "windows" | "program files" | "program files (x86)" | "programdata"
    )
}

#[cfg(test)]
mod bulk_expand_tests {
    use super::bulk_expand_excluded;

    #[test]
    fn bulk_expansion_stays_out_of_wsl_pseudo_file_systems() {
        assert!(bulk_expand_excluded(
            r"\\wsl.localhost\Ubuntu\proc",
            "proc",
            None
        ));
        assert!(bulk_expand_excluded(
            r"\\WSL.localhost\Ubuntu\mnt",
            "mnt",
            None
        ));
        assert!(!bulk_expand_excluded(
            r"\\wsl.localhost\Ubuntu\home\mnt",
            "mnt",
            None
        ));
        assert!(!bulk_expand_excluded(r"\\server\share\proc", "proc", None));
    }
    use std::path::Path;
    #[test]
    fn protected_branches_are_limited_to_the_system_drive() {
        let drive = Some(Path::new(r"C:\"));
        assert!(bulk_expand_excluded(
            r"D:\$Recycle.bin",
            "$RECYCLE.BIN",
            drive
        ));
        assert!(bulk_expand_excluded(
            r"D:\System Volume Information",
            "System Volume Information",
            None
        ));
        for name in [
            "Windows",
            "Program Files",
            "Program Files (x86)",
            "ProgramData",
        ] {
            assert!(bulk_expand_excluded(&format!(r"c:\{name}"), name, drive));
            assert!(!bulk_expand_excluded(&format!(r"D:\{name}"), name, drive));
            assert!(!bulk_expand_excluded(
                &format!(r"C:\Users\{name}"),
                name,
                drive
            ));
            assert!(!bulk_expand_excluded(&format!(r"C:\{name}"), name, None));
        }
        assert!(!bulk_expand_excluded(
            r"C:\Windows-old",
            "Windows-old",
            drive
        ));
    }
}

/// Finishes the process with `code` once the shared cleanup is done.
pub(super) fn shutdown_with(code: u32) -> Result<(), String> {
    // An answer given as the last window closed is still on its way to the application.
    super::windows_file_dialog::finish_answers();
    super::windows_preview_worker::shutdown_image_session();
    super::windows_preview_worker::shutdown_icon_session();
    super::windows_icon_persistence::shutdown();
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

impl super::MediaPlatform<image::RgbaImage, crate::utils::preview_protocol::Reply>
    for WindowsPlatform
{
    fn play_viewer_media(
        &self,
        path: &std::path::Path,
        control: &super::ViewerMediaControl,
    ) -> std::io::Result<()> {
        super::windows_viewer_media::supervise(path, control)
    }
    fn decode_preview_worker(
        &self,
        mode: &str,
        path: &std::path::Path,
    ) -> crate::utils::preview_protocol::Reply {
        super::thumbnails::worker_reply(mode, path)
    }
    fn decode_video_worker(
        &self,
        path: String,
        on_frame: &mut dyn FnMut(image::RgbaImage, std::time::Duration) -> bool,
    ) -> Result<(), crate::models::CommandError> {
        super::thumbnails::stream_video_frames_local(path, on_frame, || false)
    }
    fn stream_preview_worker(
        &self,
        path: &std::path::Path,
        on_frame: &mut dyn FnMut(image::RgbaImage, std::time::Duration) -> bool,
        cancelled: &dyn Fn() -> bool,
    ) -> std::io::Result<()> {
        super::windows_preview_worker::stream(path, on_frame, cancelled)
    }
    fn file_icon(&self, path: String, large: bool) -> Result<image::RgbaImage, String> {
        super::windows_icon_pixels::get(path, large)
    }
    fn thumbnail(&self, path: String) -> Result<image::RgbaImage, crate::models::CommandError> {
        super::thumbnails::get_thumbnail_raw(path)
    }
    fn office_thumbnail(
        &self,
        path: String,
    ) -> Result<image::RgbaImage, crate::models::CommandError> {
        super::thumbnails::get_office_thumbnail_raw(path)
    }
    fn pdf_thumbnail(&self, path: String) -> Result<image::RgbaImage, crate::models::CommandError> {
        super::thumbnails::get_pdf_thumbnail_raw(path)
    }
    fn pdf_grid_thumbnail(
        &self,
        path: String,
    ) -> Result<image::RgbaImage, crate::models::CommandError> {
        super::thumbnails::get_pdf_grid_thumbnail_raw(path)
    }
    fn video_frames(
        &self,
        path: String,
        on_frame: Box<dyn FnMut(image::RgbaImage, std::time::Duration) -> bool + Send>,
        cancelled: Box<dyn Fn() -> bool + Send>,
    ) -> Result<(), crate::models::CommandError> {
        super::thumbnails::stream_video_frames_sync(path, on_frame, cancelled)
    }
    /// Windows' own thumbnail (system cache, hardware decoding); the decoded
    /// frame at two seconds only when no shell handler provides one.
    fn video_grid_thumbnail(
        &self,
        path: String,
    ) -> Result<image::RgbaImage, crate::models::CommandError> {
        match super::thumbnails::get_video_shell_thumbnail_raw(&path) {
            Ok(image) => Ok(image),
            Err(error) => {
                log::debug!("Shell video thumbnail unavailable, decoding frames: {error}");
                super::video_thumbnail::grid_frame(path, |path, on_frame| {
                    self.video_frames(path, on_frame, Box::new(|| false))
                })
            }
        }
    }
    fn audio_cover(
        &self,
        path: &std::path::Path,
        thumbnail: bool,
    ) -> std::io::Result<Option<image::RgbaImage>> {
        use crate::utils::preview_protocol::{self, Limits, Reply};
        let side = if thumbnail { 128 } else { 512 };
        let bytes = self.run_preview_worker(
            if thumbnail {
                "audio-cover-thumbnail"
            } else {
                "audio-cover"
            },
            path,
        )?;
        match preview_protocol::decode_with(
            &bytes,
            Limits {
                pixels: (side * side * 4) as usize,
                side,
            },
        )? {
            Reply::Images { mut frames, .. } if frames.len() == 1 => {
                Ok(Some(frames.remove(0).into_buffer()))
            }
            Reply::Text(text) if text.is_empty() => Ok(None),
            Reply::Error { detail, .. } => Err(std::io::Error::other(detail)),
            _ => Err(std::io::Error::other("Invalid audio cover reply")),
        }
    }
    fn open_pdf_session(
        &self,
        path: &std::path::Path,
    ) -> Result<Box<dyn super::PdfSession<image::RgbaImage>>, crate::models::CommandError> {
        Ok(Box::new(super::windows_pdf_session::Session::open(path)?))
    }
    fn shell_new_menu(
        &self,
        folder: &str,
        icons: bool,
    ) -> Result<Vec<super::ShellNewEntry>, String> {
        super::windows_shell::new_menu::entries(folder, icons).map_err(|error| error.to_string())
    }
}

impl super::NativePlatform for WindowsPlatform {
    #[cfg(test)]
    fn set_fixture_case_sensitive(&self, path: &std::path::Path) -> std::io::Result<()> {
        super::windows_file_names::set_fixture_case_sensitive(path)
    }
    #[cfg(test)]
    fn set_fixture_file_attributes(
        &self,
        path: &std::path::Path,
        attributes: u32,
    ) -> Result<(), String> {
        use std::os::windows::ffi::OsStrExt;
        use windows::{
            core::PCWSTR,
            Win32::Storage::FileSystem::{SetFileAttributesW, FILE_FLAGS_AND_ATTRIBUTES},
        };
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe { SetFileAttributesW(PCWSTR(path.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attributes)) }
            .map_err(|error| error.to_string())
    }
}
