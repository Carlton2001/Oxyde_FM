pub use oxyde_platform_api::utils::{get_file_attributes, hardware};

#[doc(hidden)]
pub use archive_limits::ArchiveLimits;
#[doc(hidden)]
pub use oxyde_archive::utils::archive_mutation_test;
pub use oxyde_archive::utils::archive_password;
pub use oxyde_archive_codec::utils::archive_codec;
pub(crate) use oxyde_archive_protocol::utils::archive_io_failure;
pub use oxyde_archive_protocol::utils::archive_io_state;
pub use oxyde_archive_protocol::utils::archive_io_stream;
pub(crate) use oxyde_archive_protocol::utils::archive_limits;
pub use oxyde_archive_protocol::utils::archive_listing_protocol;
pub use oxyde_core::utils::archive;
pub use oxyde_platform_api::utils::archive_io_protocol;
pub mod archive_security;
pub use oxyde_core::utils::archive_volumes;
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
pub(crate) mod visibility;
pub use visibility::ShownEntries;

pub(crate) use oxyde_core::utils::char_is_mark;
pub use oxyde_core::utils::{compare_natural, remove_accents};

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
