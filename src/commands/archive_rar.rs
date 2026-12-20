use crate::{
    models::{error::ArchivePasswordFailure, CommandError, FileEntry},
    utils::{
        archive_limits::ArchiveLimits,
        archive_password::{self, ArchiveSecret},
    },
};
use oxyde_archive_codec::commands::archive_rar::{indexed_file, verify};
use std::{fs::File, path::Path};

#[path = "archive_rar/tests/rar_tests.rs"]
mod tests;
