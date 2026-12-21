#[path = "../../crates/oxyde-platform-windows/src/platform/windows_trash/tests/fixture.rs"]
mod fixture;
use crate::platform::platform;
use fixture::*;
#[test]
fn detached_metadata_is_renamed_by_handle_and_returns_a_durable_content_proof() {
    for version in [1, 2] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("$Rfixture.txt");
        let sidecar = root.path().join("$Ifixture.txt");
        let original = root.path().join("Documents/Rapport.txt");
        let bytes = metadata(version, &original.to_string_lossy());
        std::fs::write(&sidecar, &bytes).unwrap();
        let entry = selected_metadata(path, &sidecar, original);
        let detached = platform().detach_trash_metadata(&entry).unwrap().unwrap();
        assert_eq!(detached.source, sidecar);
        assert!(!sidecar.exists());
        assert_eq!(std::fs::read(&detached.backup).unwrap(), bytes);
        assert_eq!(detached.hash, blake3::hash(&bytes).to_hex().to_string());
        let file = std::fs::File::open(&detached.backup).unwrap();
        assert!(detached
            .identity
            .snapshot()
            .unwrap()
            .matches(&file)
            .unwrap());
        assert!(platform().file_attributes(&file.metadata().unwrap(), "").0);
        drop(file);
        let saved = root.path().join("saved-metadata");
        std::fs::rename(&detached.backup, &saved).unwrap();
        std::fs::rename(&saved, &detached.backup).unwrap();
        crate::systems::file_copy::remove_verified_output_identity(
            &detached.backup,
            &detached.hash,
            detached.identity.snapshot(),
        )
        .unwrap();
        assert!(!detached.backup.exists());
    }
}
