use super::{archive_metadata::indexed_file, archive_verify::verify_file};
use crate::{
    models::{error::ArchivePasswordFailure, CommandError, FileEntry},
    utils::{
        archive_limits::ArchiveLimits,
        archive_password::{self, ArchiveSecret},
    },
};
use std::{fs::File, path::Path};

#[path = "archive_rar/tests/rar_tests.rs"]
mod tests;
