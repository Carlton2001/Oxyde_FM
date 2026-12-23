//! Headless metadata only (directory or search index): no caches, preferences or GPUI.
use oxyde_archive_protocol::utils::{archive_listing_protocol, archive_password};
use oxyde_core::{models::error::CommandError, utils::path_security::validate_path};
use oxyde_platform_api::utils::archive_security::with_archive_source_on;
use oxyde_platform_linux::platform::archive_platform;
use std::io::{Read, Write};

pub fn run_if_requested() -> bool {
    let mut arguments = std::env::args_os().skip(1);
    // `listed` is a folder and the index it is taken from.
    let (index, verify, listed) = match arguments.next().as_deref() {
        Some(flag) if flag == std::ffi::OsStr::new(archive_listing_protocol::LIST_FLAG) => {
            (false, false, false)
        }
        Some(flag) if flag == std::ffi::OsStr::new(archive_listing_protocol::LISTED_FLAG) => {
            (false, false, true)
        }
        Some(flag) if flag == std::ffi::OsStr::new(archive_listing_protocol::INDEX_FLAG) => {
            (true, false, false)
        }
        Some(flag) if flag == std::ffi::OsStr::new(archive_listing_protocol::VERIFY_FLAG) => {
            (true, true, false)
        }
        _ => return false,
    };
    let result = (|| -> std::io::Result<()> {
        let mut gate = [0];
        std::io::stdin().read_exact(&mut gate)?;
        if gate != [0xA7] {
            return Err(std::io::Error::other("Invalid archive start gate"));
        }
        let secret = archive_password::receive(&mut std::io::stdin())?;
        oxyde_worker_runtime::initialize_preview_worker()?;
        let archive = arguments
            .next()
            .and_then(|value| value.into_string().ok())
            .ok_or_else(|| std::io::Error::other("Missing archive source"))?;
        let internal = if index {
            String::new()
        } else {
            arguments
                .next()
                .and_then(|value| value.into_string().ok())
                .ok_or_else(|| std::io::Error::other("Missing archive directory"))?
        };
        if arguments.next().is_some() {
            return Err(std::io::Error::other("Unexpected archive argument"));
        }
        let path = validate_path(&archive).map_err(std::io::Error::other)?;
        let result = if verify {
            std::fs::File::open(&path)
                .map_err(CommandError::from)
                .and_then(|file| {
                    oxyde_archive_codec::commands::archive_verify::verify_file(
                        &path,
                        file,
                        secret.as_ref(),
                    )
                })
                .map(|()| Vec::new())
        } else {
            with_archive_source_on(
                archive_platform(),
                &path,
                (!index).then_some(internal.as_str()),
                |file| {
                    if index || listed {
                        oxyde_archive_codec::commands::archive::index_archive_contents_local(
                            &path,
                            file,
                            secret.as_ref(),
                            &|| Ok(()),
                        )
                    } else {
                        oxyde_archive_codec::commands::archive::list_archive_contents_local(
                            &path,
                            file,
                            &internal,
                            secret.as_ref(),
                        )
                    }
                },
            )
        };
        let encode = |result, output: &mut std::io::StdoutLock<'_>| {
            if listed {
                archive_listing_protocol::encode_listed(result, &path, &internal, output)
            } else if index {
                archive_listing_protocol::encode_index(result, &path, output)
            } else {
                archive_listing_protocol::encode(result, output)
            }
        };
        let mut output = std::io::stdout().lock();
        if let Err(error) = encode(result, &mut output) {
            // Encoding validates before emitting bytes; a write failure will
            // produce a malformed response rejected by the supervising parent.
            encode(
                Err(CommandError::ArchiveError(error.to_string())),
                &mut output,
            )?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _ = writeln!(std::io::stderr(), "Archive worker failed: {error}");
    }
    // stdout was flushed. No application cleanup or user state exists here.
    let _ = oxyde_worker_runtime::finish_process_shutdown();
    true
}
