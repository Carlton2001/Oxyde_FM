use std::fs::Metadata;

pub(crate) use oxyde_archive_protocol::utils::archive_io_failure;
pub use oxyde_archive_protocol::utils::archive_io_state;
pub use oxyde_archive_protocol::utils::archive_io_stream;
pub(crate) use oxyde_archive_protocol::utils::archive_limits;
pub use oxyde_archive_protocol::utils::archive_listing_protocol;
pub use oxyde_core::utils::archive;
pub use oxyde_platform_api::utils::archive_io_protocol;
#[doc(hidden)]
pub mod archive_mutation_test;
#[doc(hidden)]
pub use archive_limits::ArchiveLimits;
pub use oxyde_archive_codec::utils::archive_codec;
pub mod archive_password;
pub mod archive_security;
pub use oxyde_core::utils::archive_volumes;
#[cfg(target_os = "windows")]
pub(crate) use oxyde_core::utils::base64_bytes;
pub use oxyde_core::utils::change_signal;
pub use oxyde_core::utils::disk_image;
pub use oxyde_core::utils::legacy_text;
pub use oxyde_core::utils::open_regular;
pub use oxyde_core::utils::path_security;
pub use oxyde_core::utils::path_text;
pub use oxyde_preview::utils::audio_metadata;
pub use oxyde_preview::utils::file_metadata;
pub use oxyde_preview::utils::preview;
pub mod preview_protocol;
#[cfg(test)]
pub(crate) mod tar_members;
pub(crate) mod visibility;
pub use visibility::ShownEntries;

pub mod hardware {
    pub fn is_network_path(path: &std::path::Path) -> bool {
        crate::platform::platform().is_network_path(path)
    }

    pub fn get_physical_disk_id(path: &std::path::Path) -> u64 {
        crate::platform::platform().volumes().physical_disk_id(path)
    }

    pub fn is_ssd(path: &std::path::Path) -> bool {
        crate::platform::platform().volumes().is_ssd(path)
    }
}

pub(crate) use oxyde_core::utils::char_is_mark;
pub use oxyde_core::utils::{compare_natural, remove_accents};

/// Returns (is_hidden, is_system, is_reparse_point) attributes from metadata
pub fn get_file_attributes(metadata: &Metadata, file_name: &str) -> (bool, bool, bool) {
    crate::platform::platform().file_attributes(metadata, file_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn test_get_file_attributes_basic() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("test.txt");
        fs::write(&file_path, "hello").unwrap();

        let metadata = fs::metadata(&file_path).unwrap();
        let (hidden, system, _) = get_file_attributes(&metadata, "test.txt");

        // On Windows, a new file is usually not hidden or system by default
        assert!(!hidden);
        assert!(!system);
    }
}
pub use oxyde_preview::utils::image_preview_decode;
pub use oxyde_preview::utils::office_document;
pub use oxyde_preview::utils::office_preview;
#[cfg(any(target_os = "windows", not(test)))]
pub(crate) mod tar_fidelity;
