use std::path::{Path, PathBuf};
pub fn metadata(version: u64, path: &str) -> Vec<u8> {
    let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
    let mut bytes = version.to_le_bytes().to_vec();
    bytes.resize(24, 0);
    if version == 2 {
        bytes.extend_from_slice(&(wide.len() as u32).to_le_bytes());
    }
    for unit in wide {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    if version == 1 {
        bytes.resize(544, 0);
    }
    bytes
}

pub fn selected_metadata(
    path: PathBuf,
    sidecar: &Path,
    original: PathBuf,
) -> crate::platform::TrashTransferEntry {
    crate::platform::TrashTransferEntry {
        path,
        metadata_path: sidecar.to_path_buf(),
        original_path: original,
        metadata_identity: crate::models::transaction::HistoryFileIdentity::from_file(
            &std::fs::File::open(sidecar).unwrap(),
        )
        .unwrap(),
        metadata_hash: blake3::hash(&std::fs::read(sidecar).unwrap())
            .to_hex()
            .to_string(),
    }
}
