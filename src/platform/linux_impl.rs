use super::{Platform, ThreadPriority};

pub struct LinuxPlatform;
pub fn install() {
    static INSTANCE: super::Target = super::Target(&LinuxPlatform);
    oxyde_platform_api::platform::install(&INSTANCE);
}

impl Platform for LinuxPlatform {
    fn office_text_preview(&self, path: String) -> Result<String, crate::models::CommandError> {
        super::thumbnails::get_office_text_preview(path)
    }
    fn office_document(&self, path: String) -> Result<String, crate::models::CommandError> {
        super::thumbnails::get_office_document(path)
    }
    fn rename_batch_item(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        parent: &std::fs::File,
        destination: &std::path::Path,
    ) -> std::io::Result<()> {
        super::linux_held::rename_batch_item(file, source, parent, destination)
    }
    fn return_freed_memory(&self) {
        // glibc keeps freed heap pages mapped until asked; other C libraries need no call.
        #[cfg(target_env = "gnu")]
        // SAFETY: malloc_trim only releases free pages and reads no caller memory.
        unsafe {
            libc::malloc_trim(0);
        }
    }
    fn window_control_style(&self) -> super::WindowControlStyle {
        super::linux_window_controls::style()
    }
    fn file_name_rules(&self, directory: &std::fs::File) -> std::io::Result<super::FileNameRules> {
        super::linux_file_names::rules(directory)
    }
    fn exclusive_rename(&self, directory: &std::fs::File) -> bool {
        super::linux_rename::exclusive_supported(directory)
    }
    fn retained_file_path(
        &self,
        _file: &std::fs::File,
        fallback: &std::path::Path,
    ) -> std::io::Result<std::path::PathBuf> {
        Ok(fallback.to_path_buf())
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
        super::linux_archive_io::run(operation, controls, handler)
    }
    fn index_archive_contents(
        &self,
        path: &std::path::Path,
        secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> Result<Vec<crate::models::FileEntry>, crate::models::CommandError> {
        super::linux_archive_list::index(path, secret, checkpoint)
    }
    fn list_archive_directory(
        &self,
        path: &std::path::Path,
        secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
        internal: &str,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> Result<Vec<crate::models::FileEntry>, crate::models::CommandError> {
        super::linux_archive_list::list(path, secret, internal, checkpoint)
    }
    fn verify_archive_password(
        &self,
        path: &std::path::Path,
        secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
    ) -> Result<(), crate::models::CommandError> {
        super::linux_archive_list::verify(path, secret)
    }
    fn open_archive_source(
        &self,
        path: &std::path::Path,
        _allow_changes: bool,
    ) -> std::io::Result<std::fs::File> {
        let file = crate::utils::open_regular::open_regular(path)?;
        if !file.metadata()?.is_file() {
            return Err(std::io::Error::other(
                "Archive source is not a regular file",
            ));
        }
        Ok(file)
    }
    fn file_identity(&self, file: &std::fs::File) -> std::io::Result<super::FileIdentity> {
        use std::os::unix::fs::MetadataExt;
        let metadata = file.metadata()?;
        let mut value = [0u8; 16];
        value[..8].copy_from_slice(&metadata.ino().to_le_bytes());
        let kind = if metadata.is_dir() && super::linux_held::renames_reset_creation(file) {
            5
        } else {
            3
        };
        Ok(super::FileIdentity::from_native(
            metadata.dev(),
            value,
            kind,
        ))
    }
    fn system_executable(
        &self,
        _executable: super::SystemExecutable,
    ) -> std::io::Result<std::path::PathBuf> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Windows system executable is unavailable on this platform",
        ))
    }
    fn hold_archive_directory(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        let metadata = std::fs::symlink_metadata(path)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(std::io::Error::other(
                "Archive parent is not an ordinary directory",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            super::linux_access::hold_directory(path, false)
        }
        #[cfg(not(target_os = "linux"))]
        {
            std::fs::File::open(path)
        }
    }
    fn hold_operation_directory(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        #[cfg(target_os = "linux")]
        {
            super::linux_access::hold_directory(path, true)
        }
        #[cfg(not(target_os = "linux"))]
        {
            std::fs::File::open(path)
        }
    }
    fn hold_resolved_operation_directory(
        &self,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        self.hold_archive_directory(path)
    }
    fn ensure_operation_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<(std::fs::File, bool)> {
        #[cfg(target_os = "linux")]
        {
            super::linux_held::ensure_directory(parent, path)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = parent;
            let created = match std::fs::create_dir(path) {
                Ok(()) => true,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => false,
                Err(error) => return Err(error),
            };
            Ok((self.hold_archive_directory(path)?, created))
        }
    }
    fn track_operation_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        #[cfg(target_os = "linux")]
        {
            super::linux_held::open_directory(parent, super::linux_held::leaf(path)?)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = parent;
            self.hold_archive_directory(path)
        }
    }
    fn create_journal_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        _hidden: bool,
    ) -> std::io::Result<std::fs::File> {
        #[cfg(target_os = "linux")]
        {
            super::linux_held::create_directory(parent, path)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = parent;
            std::fs::create_dir(path)?;
            self.hold_archive_directory(path)
        }
    }
    fn restore_journal_directory(
        &self,
        directory: &std::fs::File,
        _path: &std::path::Path,
        permissions: std::fs::Permissions,
        _hidden: bool,
    ) -> std::io::Result<()> {
        directory.set_permissions(permissions)
    }
    fn remove_empty_operation_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        expected: super::FileIdentity,
    ) -> std::io::Result<()> {
        let directory = self.track_operation_directory(parent, path)?;
        if self.file_identity(&directory)? != expected {
            return Err(std::io::Error::other(
                "Source directory changed; its replacement was preserved",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            super::linux_held::remove_directory(parent, path, &directory)
        }
        #[cfg(not(target_os = "linux"))]
        {
            std::fs::remove_dir(path)
        }
    }
    fn open_operation_file(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        read_contents: bool,
    ) -> std::io::Result<std::fs::File> {
        // Moving changes the parent's entry: the file itself needs no read permission.
        #[cfg(target_os = "linux")]
        {
            super::linux_held::open_file(parent, path, read_contents)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (parent, read_contents);
            if !std::fs::symlink_metadata(path)?.is_file() {
                return Err(std::io::Error::other(
                    "Operation source is not an ordinary file",
                ));
            }
            self.open_file_for_move(path)
        }
    }
    fn track_source_item(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        #[cfg(target_os = "linux")]
        {
            super::linux_source_selection::open(parent, path, None)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (parent, path);
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }
    fn open_source_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        #[cfg(target_os = "linux")]
        {
            super::linux_source_selection::open(parent, path, Some(true))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (parent, path);
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }
    fn open_copy_source(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        #[cfg(target_os = "linux")]
        {
            super::linux_source_selection::open(parent, path, Some(false))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (parent, path);
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }
    fn enumerate_source_directory(
        &self,
        directory: &std::fs::File,
        visitor: &mut dyn FnMut(std::ffi::OsString) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            super::linux_source_selection::enumerate(directory, visitor)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (directory, visitor);
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }
    #[cfg(target_os = "linux")]
    fn source_link_target(
        &self,
        captured: &std::fs::File,
        metadata: &std::fs::Metadata,
    ) -> Option<std::io::Result<std::path::PathBuf>> {
        metadata
            .file_type()
            .is_symlink()
            .then(|| super::linux_links::target(captured))
    }
    #[cfg(target_os = "linux")]
    fn create_link(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        target: &std::path::Path,
        replace: bool,
    ) -> std::io::Result<std::fs::File> {
        super::linux_links::create(parent, path, target, replace)
    }
    #[cfg(target_os = "linux")]
    fn rename_link(
        &self,
        source_parent: &std::fs::File,
        source: &std::path::Path,
        parent: &std::fs::File,
        destination: &std::path::Path,
        replace: bool,
    ) -> std::io::Result<std::fs::File> {
        super::linux_links::rename(source_parent, source, parent, destination, replace)
    }
    #[cfg(target_os = "linux")]
    fn remove_link(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        verify: &mut dyn FnMut(&std::fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        super::linux_links::remove(parent, path, verify)
    }
    fn open_copied_file(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        // Verifying a copy must not replace the access date it kept.
        #[cfg(target_os = "linux")]
        {
            super::linux_held::open_copy(parent, path)
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.open_operation_file(parent, path, true)
        }
    }
    fn open_rename_item(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        // Metadata-only, including the final symlink itself.
        #[cfg(target_os = "linux")]
        {
            super::linux_held::open_item(parent, path)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (parent, path);
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "Exclusive item rename is unavailable on this platform",
            ))
        }
    }
    fn rename_operation_item(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        source_parent: &std::fs::File,
        parent: &std::fs::File,
        destination: &std::path::Path,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            super::linux_held::rename_item(file, source_parent, source, parent, destination)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (file, source, source_parent, parent, destination);
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "Exclusive item rename is unavailable on this platform",
            ))
        }
    }
    fn remove_copied_file(
        &self,
        file: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()> {
        self.remove_open_file(file, path)
    }
    fn rename_operation_file(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        parent: &std::fs::File,
        destination: &std::path::Path,
        replace: bool,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            super::linux_held::rename_file(file, source, parent, destination, replace)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = parent;
            if replace {
                self.replace_open_file(file, source, destination)
            } else {
                self.rename_open_file_exclusive(file, source, destination)
            }
        }
    }
    #[cfg(target_os = "linux")]
    fn parallel_deletion(&self, path: &std::path::Path) -> bool {
        super::linux_file_tree::parallel(path)
    }
    fn remove_operation_tree(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        workers: usize,
        checkpoint: &(dyn Fn() -> std::io::Result<()> + Sync),
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            super::linux_file_tree::remove(parent, path, workers, checkpoint)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (parent, workers);
            checkpoint()?;
            if std::fs::symlink_metadata(path)?.is_dir() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            }
        }
    }
    fn create_copy_staging(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<(std::fs::File, std::fs::File)> {
        #[cfg(target_os = "linux")]
        {
            let directory = super::linux_held::create_directory(parent, path)?;
            match super::linux_held::create_file(&directory, std::path::Path::new(".pin")) {
                Ok(pin) => Ok((directory, pin)),
                Err(error) => {
                    let _ = super::linux_held::remove_directory(parent, path, &directory);
                    Err(error)
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = parent;
            std::fs::create_dir(path)?;
            let result = (|| {
                let directory = std::fs::File::open(path)?;
                let pin = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create_new(true)
                    .open(path.join(".pin"))?;
                Ok((directory, pin))
            })();
            if result.is_err() {
                let _ = std::fs::remove_dir(path);
            }
            result
        }
    }
    fn create_operation_output(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        #[cfg(target_os = "linux")]
        {
            super::linux_held::create_file(parent, path)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = parent;
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(path)
        }
    }
    fn open_copy_staging(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        self.hold_archive_directory(path)
    }
    fn remove_copy_staging(
        &self,
        directory: &std::fs::File,
        pin: std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            let pin_path = path.join(".pin");
            // Unlinked while open, a FUSE name would linger as .fuse_hidden: close first.
            let pin_file = super::linux_held::open_item(directory, &pin_path)?;
            if self.file_identity(&pin_file)? != self.file_identity(&pin)? {
                return Err(std::io::Error::other(
                    "Copy staging marker was replaced; it was kept",
                ));
            }
            drop(pin);
            super::linux_held::remove(&pin_file, &pin_path)?;
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = directory;
            drop(pin);
            std::fs::remove_file(path.join(".pin"))?;
        }
        // FUSE learns of closes asynchronously and keeps names unlinked while open as
        // .fuse_hidden files until then.
        for _ in 0..40 {
            match self.remove_staging_directory(directory, path) {
                Err(error)
                    if error.kind() == std::io::ErrorKind::DirectoryNotEmpty
                        && only_fuse_hidden(path) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                result => return result,
            }
        }
        self.remove_staging_directory(directory, path)
    }
    fn lock_cache_file(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        file.try_lock().map_err(std::io::Error::from)?;
        Ok(file)
    }
    fn read_cache_file(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        if !std::fs::symlink_metadata(path)?.is_file() {
            return Err(std::io::Error::other(
                "Cache marker is not an ordinary file",
            ));
        }
        std::fs::File::open(path)
    }
    fn write_preview_cache(
        &self,
        path: &std::path::Path,
        temporary: &std::path::Path,
        write: &mut dyn FnMut(&mut std::fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let path = std::path::absolute(path)?;
        let temporary = std::path::absolute(temporary)?;
        if path == temporary || path.parent() != temporary.parent() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Cache staging requires a separate sibling path",
            ));
        }
        std::fs::create_dir_all(
            path.parent()
                .ok_or_else(|| std::io::Error::other("Cache has no parent"))?,
        )?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| {
            write(&mut file)?;
            file.sync_all()?;
            #[cfg(target_os = "linux")]
            let _lease = super::linux_preview_quota::admit_beside(
                &path,
                &temporary,
                file.metadata()?.len(),
            )?;
            drop(file);
            std::fs::rename(&temporary, &path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }
    fn open_cache_cleanup(
        &self,
        path: &std::path::Path,
        directory: bool,
    ) -> std::io::Result<std::fs::File> {
        #[cfg(target_os = "linux")]
        {
            super::linux_cache::open_cleanup(path, directory)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (path, directory);
            // Unix flock cannot prove that external readers have closed a file.
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "Safe cache eviction requires an exclusive check",
            ))
        }
    }
    #[cfg(target_os = "linux")]
    fn confirm_cache_cleanup(&self, file: &std::fs::File) -> std::io::Result<()> {
        super::linux_cache::still_exclusive(file)
    }
    fn ensure_archive_directory(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        match std::fs::create_dir(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        self.hold_archive_directory(path)
    }
    fn create_archive_file(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
    }
    fn read_file_provenance(&self, _path: &std::path::Path) -> std::io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn write_file_provenance(&self, _path: &std::path::Path, _data: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn write_archive_output_provenance(
        &self,
        _parent: &std::fs::File,
        _file: &std::fs::File,
        _path: &std::path::Path,
        _data: &[u8],
    ) -> std::io::Result<()> {
        Ok(())
    }
    fn read_archive_output_provenance(
        &self,
        _parent: &std::fs::File,
        _file: &std::fs::File,
        _path: &std::path::Path,
    ) -> std::io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn replace_open_file(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        destination: &std::path::Path,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            super::linux_held::rename_file(
                file,
                source,
                &super::linux_held::hold_parent(destination)?,
                destination,
                true,
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = file;
            std::fs::rename(source, destination)
        }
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
        #[cfg(target_os = "linux")]
        {
            super::linux_file_copy::copy(
                source,
                destination,
                held_source,
                destination_parent,
                created,
                progress,
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (
                source,
                destination,
                held_source,
                destination_parent,
                created,
                progress,
            );
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }
    fn restore_access_date(
        &self,
        file: &std::fs::File,
        accessed: std::time::SystemTime,
    ) -> std::io::Result<()> {
        file.set_times(std::fs::FileTimes::new().set_accessed(accessed))
    }
    #[cfg(target_os = "linux")]
    fn same_mount(&self, first: &std::fs::File, second: &std::fs::File) -> std::io::Result<bool> {
        super::linux_rename::same_mount(first, second)
    }
    #[cfg(target_os = "linux")]
    fn unix_permissions(
        &self,
        path: &std::path::Path,
    ) -> Option<crate::models::permissions::UnixPermissions> {
        super::linux_permissions::read(path)
            .inspect_err(|error| log::warn!("Permissions of {}: {error}", path.display()))
            .ok()
    }
    #[cfg(target_os = "linux")]
    fn umask(&self) -> Option<u32> {
        super::linux_permissions::umask()
    }
    #[cfg(target_os = "linux")]
    fn mime_type(
        &self,
        path: &std::path::Path,
        is_dir: bool,
        language: &str,
    ) -> Option<crate::models::MimeType> {
        Some(super::linux_mime::mime_type(path, is_dir, language))
    }
    #[cfg(target_os = "linux")]
    fn content_type(&self, path: &std::path::Path, is_dir: bool) -> Option<&'static str> {
        Some(super::linux_mime::type_name(path, is_dir))
    }
    #[cfg(target_os = "linux")]
    fn content_type_matches(&self, mime: &str, pattern: &str) -> bool {
        super::linux_mime::type_matches(mime, pattern)
    }
    #[cfg(target_os = "linux")]
    fn set_unix_permissions(
        &self,
        path: &std::path::Path,
        change: &crate::models::permissions::PermissionChange,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), crate::models::permissions::PermissionError> {
        super::linux_permissions::write(path, change, cancel)
    }
    #[cfg(target_os = "linux")]
    fn extended_attributes(
        &self,
        file: &std::fs::File,
    ) -> std::io::Result<super::ExtendedAttributes> {
        super::linux_extended_attributes::read(file)
    }
    #[cfg(target_os = "linux")]
    fn restore_directory_attributes(
        &self,
        directory: &std::fs::File,
        source: &super::DirectoryAttributes,
    ) -> std::io::Result<()> {
        super::linux_file_copy::restore_directory(directory, source)
    }
    fn open_file_for_move(&self, path: &std::path::Path) -> std::io::Result<std::fs::File> {
        std::fs::File::open(path)
    }
    fn rename_open_file_exclusive(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        destination: &std::path::Path,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            super::linux_held::rename_file(
                file,
                source,
                &super::linux_held::hold_parent(destination)?,
                destination,
                false,
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = file;
            std::fs::hard_link(source, destination)?;
            if let Err(error) = std::fs::remove_file(source) {
                let _ = std::fs::remove_file(destination);
                return Err(error);
            }
            Ok(())
        }
    }
    fn sync_volume(&self, file: &std::fs::File) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            rustix::fs::syncfs(file).map_err(Into::into)
        }
        #[cfg(not(target_os = "linux"))]
        {
            file.sync_all()
        }
    }
    fn remove_open_file(
        &self,
        file: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()> {
        // The held object only, file or empty folder, never a replacement at its path.
        #[cfg(target_os = "linux")]
        {
            super::linux_held::remove(file, path)
        }
        #[cfg(not(target_os = "linux"))]
        {
            if file.metadata()?.is_dir() {
                return self.remove_open_empty_directory(file, path);
            }
            std::fs::remove_file(path)
        }
    }
    fn remove_open_empty_directory(
        &self,
        directory: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()> {
        let metadata = directory.metadata()?;
        if !metadata.is_dir() || self.file_attributes(&metadata, "").2 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Ordinary directory required",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            super::linux_held::remove(directory, path)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let parents = crate::systems::path_parents::HeldParents::new(path)?;
            self.remove_empty_operation_directory(
                parents.directory(),
                &parents.resolved_path(path)?,
                self.file_identity(directory)?,
            )
        }
    }
    fn list_trash_items(&self) -> Result<Vec<trash::TrashItem>, String> {
        trash::os_limited::list().map_err(|error| error.to_string())
    }
    fn restore_trash_items(&self, items: Vec<trash::TrashItem>) -> Result<(), String> {
        items.iter().try_for_each(super::linux_trash::restore)
    }
    fn purge_trash_items(&self, items: Vec<trash::TrashItem>) -> Result<(), String> {
        super::linux_trash::purge(&items)
    }
    fn empty_trash(&self) -> Result<(), String> {
        self.purge_trash_items(self.list_trash_items()?)
    }
    fn trash_content_path(&self, item: &trash::TrashItem) -> Option<std::path::PathBuf> {
        super::linux_trash::content_path(item)
    }
    fn trash_retention(&self) -> Result<super::TrashRetention, String> {
        super::linux_trash::retention()
    }
    fn set_trash_retention(&self, retention: &super::TrashRetention) -> Result<(), String> {
        super::linux_trash::set_retention(retention)
    }
    fn bulk_expand_excluded(&self, path: &str, name: &str) -> bool {
        super::linux_bulk_expand::excluded(path, name)
    }

    fn trash_original_path(&self, _id: &std::path::Path) -> Option<std::path::PathBuf> {
        None
    }

    fn trash_transfer_entries(
        &self,
        paths: &[std::path::PathBuf],
    ) -> Result<Vec<super::TrashTransferEntry>, String> {
        super::linux_trash::transfer::entries(paths)
    }
    fn detach_trash_metadata(
        &self,
        entry: &super::TrashTransferEntry,
    ) -> Result<Option<super::DetachedTrashMetadata>, String> {
        super::linux_trash::transfer::detach(entry)
    }

    fn launch_viewer_application(
        &self,
        application: &std::path::Path,
        path: &std::path::Path,
    ) -> std::io::Result<()> {
        use std::process::{Command, Stdio};
        let mut command = Command::new(application);
        super::linux_gpu::leave_out_of(&mut command);
        super::linux_open_files::leave_out_of(&mut command);
        command
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(parent) = path.parent() {
            command.current_dir(parent);
        }
        let mut child = command.spawn()?;
        // Waited for in the background, so that it does not stay a zombie.
        std::thread::spawn(move || child.wait());
        Ok(())
    }
    fn shortcut_info(&self, _path: &std::path::Path) -> Option<crate::models::ShortcutInfo> {
        None
    }
    fn set_shortcut_info(
        &self,
        _path: &str,
        _info: &crate::models::ShortcutInfo,
    ) -> Result<(), String> {
        Err("Shortcut editing is only available on Windows".into())
    }
    fn quick_access(&self) -> &dyn super::QuickAccess {
        &super::linux_quick_access::LinuxQuickAccess
    }

    fn document_templates(&self, show_hidden: bool) -> super::DocumentTemplates {
        super::linux_templates::templates(show_hidden)
    }

    fn create_from_document_template(
        &self,
        folder: &std::path::Path,
        template: &std::path::Path,
        names: &mut dyn Iterator<Item = String>,
    ) -> std::io::Result<std::path::PathBuf> {
        super::linux_templates::create(folder, template, names)
    }

    fn recycle_bin_usage(&self) -> Result<(u64, u64), String> {
        super::linux_trash::usage()
    }

    fn recycle_bin_config(
        &self,
        _path: String,
    ) -> Result<crate::commands::ops::TrashSystemConfig, String> {
        Err("Recycle bin capacity settings are not supported on Linux".into())
    }
    fn set_recycle_bin_config(
        &self,
        _config: crate::commands::ops::TrashSystemConfig,
    ) -> Result<(), String> {
        Err("Recycle bin capacity settings are not supported on Linux".into())
    }

    fn finish_process_shutdown(&self) -> Result<(), String> {
        // An application waiting for its file gets the answer before the process ends.
        super::linux_portal::finish();
        Ok(())
    }

    fn initialize_preview_worker(&self) -> std::io::Result<()> {
        super::linux_worker::exit_with_parent();
        Ok(())
    }

    fn run_preview_worker(&self, mode: &str, path: &std::path::Path) -> std::io::Result<Vec<u8>> {
        super::linux_preview::run(mode, path)
    }

    fn office_search_text(
        &self,
        path: &std::path::Path,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> std::io::Result<String> {
        super::linux_preview::office_search(path, checkpoint)
    }

    fn run_pdf_session_worker(&self, path: &std::path::Path) -> std::io::Result<()> {
        super::linux_pdf::run_session(path)
    }

    fn viewer_media_parent(&self, handle: raw_window_handle::RawWindowHandle) -> Option<u64> {
        // Only tells the Viewer's windows apart: GPUI paints the frames itself.
        use raw_window_handle::RawWindowHandle;
        match handle {
            RawWindowHandle::Wayland(handle) => Some(handle.surface.as_ptr() as u64),
            RawWindowHandle::Xlib(handle) => Some(handle.window),
            RawWindowHandle::Xcb(handle) => Some(u64::from(handle.window.get())),
            _ => None,
        }
    }

    fn run_viewer_media_worker(&self, path: &std::path::Path) -> std::io::Result<()> {
        super::linux_media::run(path)
    }

    fn run_media_registry_worker(&self) -> std::io::Result<()> {
        super::linux_gstreamer::refresh_registry()
    }

    fn install_disk_image_autoplay_handler(
        &self,
        _window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        Ok(())
    }
    fn volumes(&self) -> &dyn super::Volumes {
        &super::linux_volumes::LinuxVolumes
    }
    fn list_network_shares(&self, uri: &str) -> Result<Vec<crate::models::FileEntry>, String> {
        let children = super::linux_gio::children(uri).map_err(|error| error.to_string())?;
        Ok(children
            .into_iter()
            .map(|child| crate::models::FileEntry {
                name: child.name,
                path: child.uri,
                // A share's size stays unknown (not calculated), not zero: « Empty » would be wrong.
                is_dir: child.directory,
                ..Default::default()
            })
            .collect())
    }
    fn is_remote_uri(&self, text: &str) -> bool {
        super::linux_gio::is_remote_uri(text)
    }
    fn connect_remote(
        &self,
        uri: &str,
        ask: &mut dyn FnMut(&super::RemotePrompt) -> super::RemoteAnswer,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<super::RemoteLocation, super::RemoteError> {
        let location = super::linux_gio::connect(uri, ask, cancel)?;
        // Remembered as Nautilus does; the neighborhood is no server to come back to.
        if !uri.to_ascii_lowercase().starts_with("network:") {
            super::linux_gio::servers::remember(uri, None);
        }
        Ok(location)
    }
    fn map_network_drive(
        &self,
        _letter: String,
        _path: String,
        _reconnect: bool,
        _username: Option<String>,
        _password: Option<String>,
    ) -> Result<(), String> {
        Err("Network drive mapping is only available on Windows".into())
    }
    fn disconnect_network_drive(
        &self,
        _path: String,
        _force: bool,
    ) -> Result<(), super::NetworkDisconnectError> {
        Err(super::NetworkDisconnectError::Other(
            "Network drive disconnect is only available on Windows".into(),
        ))
    }
    fn file_icon_source(&self, path: &str, _is_dir: bool, _preserve_path: bool) -> String {
        path.to_string()
    }

    fn set_hidden_attribute(&self, _path: &std::path::Path, _hidden: bool) -> Result<(), String> {
        // Linux uses dot-prefixed names for app-owned staging files.
        Ok(())
    }

    fn mount_place(&self, path: &std::path::Path) -> Option<super::MountPlace> {
        super::linux_mount_place::status_at(path)
            .ok()
            .map(|status| status.place.shared())
    }

    fn folder_denies_writes(&self, path: &std::path::Path) -> bool {
        super::linux_write_access::denies_writes(path)
    }

    fn denied_subfolders(&self, folder: &std::path::Path, subfolders: Vec<String>) -> Vec<String> {
        super::linux_write_access::denied_subfolders(folder, subfolders)
    }

    fn undeletable_entries(&self, folder: &std::path::Path) -> Vec<String> {
        super::linux_write_access::undeletable_entries(folder)
    }

    fn is_network_path(&self, path: &std::path::Path) -> bool {
        super::hardware::is_network_path(path)
    }
    fn listing_limit(&self, path: &std::path::Path) -> Option<std::time::Duration> {
        super::linux_gio::listing_limit(path)
    }
    /// GVfs's FUSE view of a network share has no trash to send to: Nautilus offers the
    /// permanent deletion there.
    fn has_recycle_bin(&self, path: &std::path::Path) -> bool {
        !super::linux_gio::fuse_root().is_some_and(|root| path.starts_with(root))
    }

    /// Nautilus' « Networks »: servers GVfs discovers by WS-Discovery, DNS-SD and SMB,
    /// then the recent servers it does not announce.
    fn list_network_vicinity(&self) -> Result<Vec<crate::models::FileEntry>, String> {
        let mut entries = self.list_network_shares("network:///")?;
        let known = |uri: &str| entries.iter().any(|entry| same_location(&entry.path, uri));
        let recent: Vec<_> = super::linux_gio::servers::recent()
            .into_iter()
            .filter(|server| !known(&server.uri))
            .map(|server| crate::models::FileEntry {
                name: server.title.unwrap_or_else(|| server.uri.clone()),
                path: server.uri,
                is_dir: true,
                network_details: Some(crate::models::file_entry::NetworkDetails {
                    recent: true,
                    ..Default::default()
                }),
                ..Default::default()
            })
            .collect();
        entries.extend(recent);
        Ok(entries)
    }

    fn forget_recent_server(&self, uri: &str) {
        super::linux_gio::servers::forget(uri);
    }

    fn shell_delete(&self, paths: &[std::path::PathBuf], recycle: bool) -> Result<(), String> {
        if recycle {
            return paths.iter().try_for_each(|path| {
                super::linux_trash::send::send(path, None)
                    .map(drop)
                    .map_err(|error| error.message(path))
            });
        }
        for path in paths {
            let kind = std::fs::symlink_metadata(path)
                .map_err(|error| error.to_string())?
                .file_type();
            let removed = if kind.is_dir() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            };
            removed.map_err(|error| match error.kind() {
                std::io::ErrorKind::PermissionDenied => crate::models::error::DeleteAccessDenied {
                    path: path.to_string_lossy().into_owned(),
                }
                .to_string(),
                _ => error.to_string(),
            })?;
        }
        Ok(())
    }

    /// The trash entry is the receipt: Undo restores that entry, Redo checks the object.
    fn shell_delete_tracked(
        &self,
        path: &std::path::Path,
        proof: Option<crate::models::transaction::HistoryFileIdentity>,
    ) -> super::ShellDeleteOutcome {
        match super::linux_trash::send::send(path, proof) {
            Ok(sent) => super::ShellDeleteOutcome {
                completed: true,
                error: None,
                effects: vec![crate::models::transaction::HistoryDeletedItem::trashed(
                    path.to_string_lossy().into_owned(),
                    sent.identity,
                    sent.content,
                )],
                destroyed: false,
            },
            Err(error) => super::ShellDeleteOutcome::from_result(Err(error.message(path))),
        }
    }

    fn set_thread_priority(&self, priority: ThreadPriority) {
        super::linux_io_priority::set(priority);
    }

    fn file_attributes(&self, _metadata: &std::fs::Metadata, name: &str) -> (bool, bool, bool) {
        // GIO treats dot files as hidden and `~` files as backups; Nautilus hides both.
        (name.starts_with('.') || name.ends_with('~'), false, false)
    }

    fn listed_hidden_names(
        &self,
        directory: &std::path::Path,
    ) -> std::collections::HashSet<String> {
        super::linux_hidden_list::read(directory)
    }

    fn file_clipboard(&self) -> &dyn super::FileClipboard {
        &super::linux_file_clipboard::LinuxFileClipboard
    }

    fn prefer_display_gpu(&self) -> Option<String> {
        super::linux_gpu::prefer_display_gpu()
    }

    fn raise_open_file_limit(&self) -> Option<String> {
        super::linux_open_files::raise()
    }

    fn installation(&self) -> super::Installation {
        super::linux_update::installation()
    }

    fn download(&self, url: &str, limit: usize) -> std::io::Result<Vec<u8>> {
        super::linux_download::download(url, limit)
    }

    fn verify_openpgp(&self, data: &std::path::Path, signature: &[u8]) -> std::io::Result<()> {
        super::linux_signature::verify(data, signature)
    }

    fn launch_update(&self, archive: &std::path::Path) -> std::io::Result<()> {
        super::linux_update::install(archive)
    }

    fn startup_locations(&self) -> Vec<String> {
        let current = std::env::current_dir().unwrap_or_default();
        let arguments = std::env::args_os()
            .skip(1)
            .filter(|argument| argument != super::linux_portal::LAUNCH);
        super::linux_startup::locations(arguments, &current)
    }

    fn claim_instance(&self, locations: &[String]) -> super::InstanceClaim {
        super::linux_instance::claim(locations)
    }

    fn started_for_file_chooser(&self) -> bool {
        super::linux_portal::launched()
    }

    fn answering_file_chooser(&self) -> bool {
        super::linux_portal::answering()
    }

    fn hand_off_file_choosers(&self) {
        super::linux_portal::hand_off();
    }

    fn relay_file_chooser(&self) {
        super::linux_portal::relay();
    }

    fn regional_locale(&self) -> Option<String> {
        ["LC_ALL", "LC_TIME", "LANG"]
            .into_iter()
            .filter_map(|key| std::env::var(key).ok())
            .find(|value| !value.is_empty())
    }
    fn calendar_timezone_signature(&self) -> Option<String> {
        None
    }

    fn interface_locale(&self) -> Option<String> {
        ["LC_ALL", "LANGUAGE", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|key| std::env::var(key).ok())
            .find(|value| !value.is_empty())
            .and_then(|value| {
                value
                    .split(':')
                    .find(|locale| !locale.is_empty())
                    .map(str::to_owned)
            })
    }
    /// xdg-open hands the item to the desktop and exits with its verdict; outside a
    /// desktop it may run the application itself, which is then reaped in the background.
    fn open_item(&self, path: &str) -> Result<(), String> {
        use std::process::Stdio;
        let mut command = std::process::Command::new("xdg-open");
        super::linux_gpu::leave_out_of(&mut command);
        super::linux_open_files::leave_out_of(&mut command);
        let mut child = command
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("xdg-open: {error}"))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            match child.try_wait().map_err(|error| error.to_string())? {
                Some(status) if status.success() => return Ok(()),
                Some(status) => {
                    // GNOME's gio reports a missing file and a missing application alike.
                    return Err(match status.code() {
                        Some(3) => "xdg-open misses a required tool".to_string(),
                        _ => format!("The desktop could not open {path}"),
                    });
                }
                None if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                None => {
                    std::thread::spawn(move || child.wait());
                    return Ok(());
                }
            }
        }
    }

    fn offers_open_with(&self) -> bool {
        cfg!(target_os = "linux")
    }
    #[cfg(target_os = "linux")]
    fn open_with_choices(
        &self,
        paths: &[String],
    ) -> Result<Vec<crate::models::ApplicationChoice>, String> {
        super::linux_gio::applications::choices(paths)
    }
    #[cfg(target_os = "linux")]
    fn open_with(&self, id: &str, paths: &[String], remember: bool) -> Result<(), String> {
        super::linux_gio::applications::launch(id, paths, remember)
    }
    #[cfg(target_os = "linux")]
    fn opens_folders_by_default(&self) -> Option<bool> {
        super::linux_gio::applications::opens_folders()
    }
    #[cfg(target_os = "linux")]
    fn open_folders_by_default(
        &self,
        enabled: bool,
        previous: Option<&str>,
    ) -> Result<Option<String>, String> {
        let replaced = super::linux_gio::applications::open_folders(enabled, previous)?;
        super::linux_instance::serve_file_manager(enabled);
        Ok(replaced)
    }
    fn chooses_files(&self) -> Option<bool> {
        super::linux_portal::state()
    }
    fn choose_files(&self, enabled: bool) -> Result<(), String> {
        super::linux_portal::set(enabled)
    }

    fn offers_terminal(&self) -> bool {
        true
    }
    fn open_terminal(&self, path: &str) -> Result<(), String> {
        super::linux_terminal::open(&crate::utils::path_text::decode(path))
    }

    /// Linux desktops share no properties dialog; Oxyde's own Properties window serves
    /// them, and the interface offers no system button. `gio open` used to open the item.
    /// The network neighbourhood has no such window: its properties are the system's.
    fn show_properties_dialog(&self, path: &str) {
        if path == "__network_vincinity__" {
            super::linux_settings::open_network_settings();
        }
    }

    fn install_pointer_capture(
        &self,
        _window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        // X11/Wayland already provide a button grab through GPUI.
        Ok(())
    }

    fn set_window_owner(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        // Owned windows are opened as GPUI floating windows, parented by Wayland/X11 at creation.
        Ok(())
    }

    fn set_application_icon(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _icon_bytes: &[u8],
    ) {
        // Desktops take the icon from the entry named by the window's app id.
    }

    fn configure_hover_window(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        Err("Native hover windows are unavailable on this platform".into())
    }

    fn place_hover_window(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _size: Option<(f32, f32, f32)>,
        _scale: f32,
    ) -> Result<(), String> {
        Err("Native hover windows are unavailable on this platform".into())
    }

    fn set_popup_anchor(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _bounds: Option<(f32, f32, f32, f32)>,
        _open_left: bool,
        _beside: bool,
        _above: bool,
    ) -> Result<(), String> {
        Err("Native popup anchors are unavailable on this platform".into())
    }

    fn configure_fixed_dialog(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        Err("Fixed dialog placement is unavailable on this platform".into())
    }

    fn follow_fixed_dialog_owner(
        &self,
        _owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        Ok(())
    }

    fn configure_menu_window(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _owner: raw_window_handle::RawWindowHandle,
        _coordinate_owner: raw_window_handle::RawWindowHandle,
        _interactive: bool,
    ) -> Result<(), String> {
        Err("Native popup menus unavailable".into())
    }
    fn popup_point_to_owner(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _owner: raw_window_handle::RawWindowHandle,
        point: (f32, f32),
    ) -> Result<(f32, f32), String> {
        Ok(point)
    }
    fn popup_family_active(&self, _owner: raw_window_handle::RawWindowHandle) -> bool {
        false
    }
    fn popup_work_area_size(
        &self,
        _window: raw_window_handle::RawWindowHandle,
    ) -> Result<(f32, f32), String> {
        Err("Native popup work area unavailable".into())
    }
}

impl LinuxPlatform {
    /// The staging folder itself, by its held identity.
    fn remove_staging_directory(
        &self,
        directory: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            super::linux_held::remove(directory, path)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = directory;
            std::fs::remove_dir(path)
        }
    }
}

fn only_fuse_hidden(directory: &std::path::Path) -> bool {
    std::fs::read_dir(directory).is_ok_and(|mut entries| {
        entries.all(|entry| {
            entry.is_ok_and(|entry| {
                entry
                    .file_name()
                    .as_encoded_bytes()
                    .starts_with(b".fuse_hidden")
            })
        })
    })
}

/// Two URIs of one location, whatever their case or trailing slash.
fn same_location(left: &str, right: &str) -> bool {
    left.trim_end_matches('/')
        .eq_ignore_ascii_case(right.trim_end_matches('/'))
}

impl super::MediaPlatform<image::RgbaImage, crate::utils::preview_protocol::Reply>
    for LinuxPlatform
{
    fn play_viewer_media(
        &self,
        path: &std::path::Path,
        control: &super::ViewerMediaControl,
    ) -> std::io::Result<()> {
        super::linux_media::supervise(path, control)
    }
    fn decode_preview_worker(
        &self,
        mode: &str,
        path: &std::path::Path,
    ) -> crate::utils::preview_protocol::Reply {
        super::linux_preview::reply(mode, path)
    }
    fn decode_video_worker(
        &self,
        path: String,
        on_frame: &mut dyn FnMut(image::RgbaImage, std::time::Duration) -> bool,
    ) -> Result<(), crate::models::CommandError> {
        super::linux_video::decode(&crate::utils::path_text::decode(&path), on_frame)
    }
    fn file_icon(&self, _path: String, _large: bool) -> Result<image::RgbaImage, String> {
        Err("Native icons unavailable".into())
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
        super::linux_pdf::thumbnail(&crate::utils::path_text::decode(&path), false)
    }
    fn pdf_grid_thumbnail(
        &self,
        path: String,
    ) -> Result<image::RgbaImage, crate::models::CommandError> {
        super::linux_pdf::thumbnail(&crate::utils::path_text::decode(&path), true)
    }
    fn video_frames(
        &self,
        path: String,
        mut on_frame: Box<dyn FnMut(image::RgbaImage, std::time::Duration) -> bool + Send>,
        cancelled: Box<dyn Fn() -> bool + Send>,
    ) -> Result<(), crate::models::CommandError> {
        Ok(super::linux_video::stream(
            &crate::utils::path_text::decode(&path),
            &mut on_frame,
            &cancelled,
        )?)
    }
    fn video_grid_thumbnail(
        &self,
        path: String,
    ) -> Result<image::RgbaImage, crate::models::CommandError> {
        use crate::utils::preview_protocol::{self, Limits, Reply};
        let bytes = super::linux_preview::run("video-grid", std::path::Path::new(&path))?;
        match preview_protocol::decode_with(
            &bytes,
            Limits {
                pixels: 128 * 128 * 4,
                side: 128,
            },
        )? {
            Reply::Images { mut frames, .. } if frames.len() == 1 => {
                Ok(frames.remove(0).into_buffer())
            }
            Reply::Error { detail, .. } => Err(crate::models::CommandError::Other(detail)),
            _ => Err(crate::models::CommandError::Other(
                "Unexpected video thumbnail reply".into(),
            )),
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
        Ok(Box::new(super::linux_pdf::Session::open(path)?))
    }
}

impl super::NativePlatform for LinuxPlatform {}
