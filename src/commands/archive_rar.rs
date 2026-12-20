#[cfg(test)]
use crate::{
    models::{error::ArchivePasswordFailure, CommandError, FileEntry},
    utils::{
        archive_limits::ArchiveLimits,
        archive_password::{self, ArchiveSecret},
    },
};
pub(super) use oxyde_archive_codec::commands::archive_rar::{
    decode, indexed_file, verify, Sources,
};
#[cfg(test)]
use std::{fs::File, path::Path};

#[cfg(test)]
#[path = "archive_rar/tests/rar_tests.rs"]
mod tests;
