use crate::{
    models::error::ArchivePasswordFailure,
    utils::archive_password::{self, ArchiveSecret},
};
pub(crate) use oxyde_archive_codec::commands::archive_verify::verify_file;
use std::{fs::File, path::Path};

#[path = "archive_verify/tests/verify_tests.rs"]
mod tests;
