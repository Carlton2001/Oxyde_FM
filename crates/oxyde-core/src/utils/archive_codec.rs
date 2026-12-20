use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Codec {
    Gzip,
    Xz,
    Bzip2,
    Zstd,
    Lz4,
    Lzma,
}

impl Codec {
    /// Single compressed file suffix, without the TAR forms.
    pub fn from_extension(extension: &str) -> Option<Self> {
        Some(match extension {
            "gz" => Self::Gzip,
            "xz" => Self::Xz,
            "bz2" => Self::Bzip2,
            "zst" => Self::Zstd,
            "lz4" => Self::Lz4,
            "lzma" => Self::Lzma,
            _ => return None,
        })
    }

    /// LZMA-alone is legacy and stays read-only.
    pub fn writable(self) -> bool {
        self != Self::Lzma
    }
}
