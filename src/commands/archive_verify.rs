#[cfg(test)]
use crate::{
    models::error::ArchivePasswordFailure,
    utils::archive_password::{self, ArchiveSecret},
};
pub(crate) use oxyde_archive_codec::commands::archive_verify::verify_file;
#[cfg(test)]
use std::{fs::File, path::Path};

#[cfg(test)]
#[path = "archive_verify/tests/verify_tests.rs"]
mod tests;
