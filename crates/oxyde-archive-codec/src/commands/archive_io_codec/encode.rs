use super::*;
use zip::write::{FullFileOptions, SimpleFileOptions};
#[path = "gathered.rs"]
mod gathered;
#[path = "parallel.rs"]
mod parallel;
#[cfg(test)]
#[path = "tests/zip64.rs"]
mod zip64_tests;
use parallel::*;

/// ZIP64 headers from this size on: past 4 GiB the writer refuses a member
/// opened without them, and DEFLATE can grow incompressible data a little.
const ZIP64_FROM: u64 = 0xF000_0000;

/// Options of one ZIP member, written whole or by a parallel job.
pub(super) fn zip_options(entry: &Entry, level: i64) -> FullFileOptions<'static, 'static> {
    let options = plain_options(entry, level).into_full_options();
    match &entry.extras {
        Some(extras) if !extras.comment.is_empty() => {
            options.with_file_comment(extras.comment.as_str())
        }
        _ => options,
    }
}

fn plain_options(entry: &Entry, level: i64) -> SimpleFileOptions {
    let mut options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(level))
        .large_file(entry.size >= ZIP64_FROM);
    if entry.special.is_some() {
        // As Info-ZIP: a target gains nothing from it.
        options = options
            .compression_method(zip::CompressionMethod::Stored)
            .compression_level(None);
    }
    // Without a mode, the archive says nothing instead of the one the writer would make up.
    let usual = member_attributes::usual(entry.directory);
    let attributes = member_attributes::written(entry).unwrap_or(usual.into());
    // The attributes of Windows have no mode in their high half.
    let system = if attributes >> 16 == 0 {
        zip::System::Dos
    } else {
        zip::System::Unix
    };
    options = options.external_attributes(attributes).system(system);
    // Without one, the writer stamps every member with the current time.
    match super::zip_time::to_zip(entry.modified) {
        Some(date) => options.last_modified_time(date),
        None => options,
    }
}

fn turbo<T: Exchange>(connection: &Connection<T>) -> io::Result<bool> {
    Ok(connection.lock().map_err(|_| invalid())?.turbo())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode<T: Exchange>(
    connection: &Connection<T>,
    format: Format,
    quality: Quality,
    entries: u64,
    output_limit: u64,
    memory: u64,
    password: Option<&ArchiveSecret>,
    comment: Vec<u8>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<(), CommandError> {
    // AES encrypts each 7z block: the key comes before the compressor.
    let seven_methods = |plan: SevenPlan, bytes: u64| -> Vec<sevenz_rust2::EncoderConfiguration> {
        let mut methods = Vec::new();
        if let Some(password) = password {
            methods.push(
                sevenz_rust2::encoder_options::AesEncoderOptions::new(
                    archive_password::seven_password(password),
                )
                .into(),
            );
        }
        methods.push(plan.options(bytes).into());
        methods
    };
    budget.check_entry_count(entries.try_into().map_err(|_| invalid())?)?;
    budget.checkpoint(checkpoint)?;
    let output = Writer::new(connection.clone(), output_limit);
    let level = match quality {
        Quality::Fast => 1,
        Quality::Normal => 6,
        Quality::Best => 9,
    };
    match format {
        Format::Zip => {
            // raw_copy_file copies in small blocks; coalesce them before IPC.
            let mut writer = zip::ZipWriter::new(gathered::Gathered::new(output));
            let comment = comment.into_boxed_slice();
            writer.set_raw_comment(comment).map_err(io::Error::other)?;
            let mut jobs = ZipJobs::new(memory);
            for id in 0..entries {
                budget.checkpoint(checkpoint)?;
                let Some(entry) = metadata(connection, id, false)? else {
                    continue;
                };
                budget.entry(&entry.name, entry.size)?;
                notify(connection, Frame::new(Message::Begin { id }))?;
                // Encryption happens as the writer stores: compressed jobs cannot be copied raw.
                let count = if password.is_some() {
                    1
                } else {
                    threads(turbo(connection)?)
                };
                while jobs.full(entry.size.min(ZIP_BUFFER), count) {
                    jobs.drain_one(&mut writer, checkpoint)?;
                }
                if count > 1 && entry.size <= ZIP_BUFFER {
                    let mut data = Vec::with_capacity(entry.size as usize);
                    let mut reader = io::BufReader::with_capacity(
                        MAX_BLOCK,
                        Reader::new(connection.clone(), id, entry.size),
                    );
                    if !entry.directory
                        && budget.copy(&mut reader, &mut data, checkpoint)? != entry.size
                    {
                        return Err(invalid().into());
                    }
                    notify(connection, Frame::new(Message::End { id }))?;
                    jobs.push(entry, data, level)?;
                    continue;
                }
                jobs.drain(&mut writer, checkpoint)?;
                let options = zip_options(&entry, level);
                if entry.directory {
                    // A folder holds no data to encrypt.
                    writer
                        .add_directory(format!("{}/", entry.name.trim_end_matches('/')), options)
                        .map_err(io::Error::other)?;
                } else {
                    let options = match password {
                        Some(password) => {
                            options.with_aes_encryption(zip::AesMode::Aes256, password.expose())
                        }
                        None => options,
                    };
                    writer
                        .start_file(entry.name, options)
                        .map_err(io::Error::other)?;
                    let mut reader = io::BufReader::with_capacity(
                        MAX_BLOCK,
                        Reader::new(connection.clone(), id, entry.size),
                    );
                    if budget.copy(&mut reader, &mut writer, checkpoint)? != entry.size {
                        return Err(invalid().into());
                    }
                }
                notify(connection, Frame::new(Message::End { id }))?;
            }
            jobs.drain(&mut writer, checkpoint)?;
            writer.finish().map_err(io::Error::other)?.flush()?;
        }
        Format::SevenZip => {
            // AES writes its blocks of 16 bytes one by one.
            let output = io::BufWriter::with_capacity(MAX_BLOCK, output);
            let mut writer = sevenz_rust2::ArchiveWriter::new(output)
                .map_err(super::super::archive_seven_open::archive_error)?;
            // Reassessed at each solid block or large file, when Turbo may have changed.
            let plan = || -> io::Result<SevenPlan> {
                let threads = threads(turbo(connection)?);
                Ok(SevenPlan::new(level as u32, threads, memory))
            };
            // The header, which holds the names, is encrypted with the writer's own methods:
            // a block compressed elsewhere does not set them.
            writer.set_content_methods(seven_methods(plan()?, 0));
            let mut jobs = SolidJobs::new();
            let mut solid = Solid::new();
            let mut solid_bytes = 0u64;
            for id in 0..entries {
                budget.checkpoint(checkpoint)?;
                let Some(entry) = metadata(connection, id, false)? else {
                    continue;
                };
                budget.entry(&entry.name, entry.size)?;
                notify(connection, Frame::new(Message::Begin { id }))?;
                let mut seven = if entry.directory {
                    sevenz_rust2::ArchiveEntry::new_directory(&entry.name)
                } else {
                    sevenz_rust2::ArchiveEntry::new_file(&entry.name)
                };
                if let Some(attributes) = member_attributes::written(&entry) {
                    // As 7-Zip and p7zip mark the attributes that hold a mode.
                    let marked = if attributes >> 16 == 0 { 0 } else { 0x8000 };
                    seven.has_windows_attributes = true;
                    seven.windows_attributes = attributes | marked;
                }
                for (time, value, flag) in [
                    (
                        entry.modified,
                        &mut seven.last_modified_date,
                        &mut seven.has_last_modified_date,
                    ),
                    (
                        entry.created,
                        &mut seven.creation_date,
                        &mut seven.has_creation_date,
                    ),
                    (
                        entry.accessed,
                        &mut seven.access_date,
                        &mut seven.has_access_date,
                    ),
                ] {
                    if let Some(time) = time {
                        if let Ok(date) = time.system()?.try_into() {
                            *value = date;
                            *flag = u64::from(date) > 0;
                        }
                    }
                }
                if entry.directory {
                    // Directory metadata needs no stream. Keep the buffered file
                    // block across directories instead of restarting its dictionary.
                    writer
                        .push_archive_entry(seven, None::<io::Empty>)
                        .map_err(super::super::archive_seven_open::archive_error)?;
                    notify(connection, Frame::new(Message::End { id }))?;
                    continue;
                }
                if solid_bytes + entry.size > SOLID_BUFFER {
                    let plan = plan()?;
                    jobs.compress(
                        plan,
                        seven_methods(plan, solid_bytes),
                        std::mem::take(&mut solid),
                        &mut writer,
                        connection,
                        checkpoint,
                    )?;
                    solid_bytes = 0;
                }
                if !entry.directory && entry.size <= SOLID_BUFFER {
                    let mut bytes = Vec::with_capacity(entry.size as usize);
                    let mut reader = io::BufReader::with_capacity(
                        MAX_BLOCK,
                        Reader::new(connection.clone(), id, entry.size),
                    );
                    if budget.copy(&mut reader, &mut bytes, checkpoint)? != entry.size {
                        return Err(invalid().into());
                    }
                    solid_bytes += entry.size;
                    solid.push((seven, bytes));
                    notify(connection, Frame::new(Message::End { id }))?;
                    continue;
                }
                // lzma-rust2 0.22 keeps at most one chunk per thread in flight, so
                // large files no longer need a single-threaded stream to bound memory.
                jobs.drain_to(0, &mut writer, checkpoint)?;
                writer.set_content_methods(seven_methods(plan()?, entry.size));
                let reader = (!entry.directory).then(|| {
                    io::BufReader::with_capacity(
                        MAX_BLOCK,
                        Reader::new(connection.clone(), id, entry.size),
                    )
                });
                let encoded = writer
                    .push_archive_entry(seven, reader)
                    .map_err(super::super::archive_seven_open::archive_error)?;
                if !entry.directory && encoded.size() != entry.size {
                    return Err(invalid().into());
                }
                notify(connection, Frame::new(Message::End { id }))?;
            }
            let plan = plan()?;
            let methods = seven_methods(plan, solid_bytes);
            jobs.compress(plan, methods, solid, &mut writer, connection, checkpoint)?;
            jobs.drain_to(0, &mut writer, checkpoint)?;
            writer.finish()?.flush()?;
        }
        Format::Tar => {
            let mut writer = tar::Builder::new(io::BufWriter::with_capacity(MAX_BLOCK, output));
            encode_tar(connection, entries, &mut writer, budget, checkpoint)?;
            writer.into_inner()?.flush()?;
        }
        format if format.tar_codec().is_some_and(|codec| codec.writable()) => {
            let level = match quality {
                Quality::Fast => crate::utils::archive_codec::Level::Fast,
                Quality::Normal => crate::utils::archive_codec::Level::Normal,
                Quality::Best => crate::utils::archive_codec::Level::Best,
            };
            // Thread count is fixed at stream start; a later Turbo change has no effect.
            let encoder = crate::utils::archive_codec::encoder_within(
                encoder_memory(memory),
                format.tar_codec().ok_or_else(invalid)?,
                io::BufWriter::with_capacity(MAX_BLOCK, output),
                level,
                threads(turbo(connection)?),
            )?;
            let mut writer = tar::Builder::new(encoder);
            encode_tar(connection, entries, &mut writer, budget, checkpoint)?;
            writer.into_inner()?.finish()?.flush()?;
        }
        _ => return Err(invalid().into()),
    }
    Ok(())
}

fn encode_tar<T: Exchange, W: Write>(
    connection: &Connection<T>,
    entries: u64,
    writer: &mut tar::Builder<W>,
    budget: &ArchiveBudget,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> io::Result<()> {
    for id in 0..entries {
        budget.checkpoint(checkpoint)?;
        let Some(entry) = metadata(connection, id, true)? else {
            continue;
        };
        budget.entry(&entry.name, entry.size)?;
        notify(connection, Frame::new(Message::Begin { id }))?;
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(match entry.special {
            None if entry.directory => tar::EntryType::Directory,
            None => tar::EntryType::Regular,
            Some(Special::SymbolicLink) => tar::EntryType::Symlink,
            Some(Special::HardLink) => tar::EntryType::Link,
            Some(_) => return Err(invalid()),
        });
        let mut content = io::BufReader::with_capacity(
            MAX_BLOCK,
            Reader::new(connection.clone(), id, entry.size),
        );
        let mut size = entry.size;
        let extras = entry.extras.as_deref();
        let records = extras.iter().flat_map(|extras| &extras.records);
        let mut records: Vec<(&str, &[u8])> = records
            .map(|record| (record.key.as_str(), record.value.as_slice()))
            .collect();
        let mut target = Vec::new();
        if entry.special.is_some() {
            // The header holds the target, byte for byte: `append_link` would tidy it.
            if budget.copy(&mut content, &mut target, checkpoint)? != size {
                return Err(invalid());
            }
            size = 0;
            if records.is_empty() {
                append_target(writer, &mut header, &target)?;
            } else {
                let room = header.as_old().linkname.len();
                header.set_link_name_literal(&target[..target.len().min(room)])?;
                if target.len() > room {
                    records.push(("linkpath", &target));
                }
            }
        }
        if let Some(owner) = extras.and_then(|extras| extras.owner.as_ref()) {
            header.set_uid(owner.user);
            header.set_gid(owner.group);
            header.set_username(&owner.user_name)?;
            header.set_groupname(&owner.group_name)?;
        }
        header.set_size(size);
        header.set_mode(entry.mode);
        if let Some(time) = entry.modified.filter(|time| time.seconds >= 0) {
            header.set_mtime(time.seconds as u64);
        }
        let room = header.as_old().name.len();
        if records.is_empty() || entry.name.len() <= room {
            writer.append_pax_extensions(records)?;
            writer.append_data(&mut header, &entry.name, content)?;
        } else {
            // Not in a record of GNU, which some programs do not read together with those.
            records.push(("path", entry.name.as_bytes()));
            writer.append_pax_extensions(records)?;
            let shown = &entry.name.as_bytes()[..entry.name.floor_char_boundary(room)];
            header.as_old_mut().name[..shown.len()].copy_from_slice(shown);
            header.set_cksum();
            writer.append(&header, content)?;
        }
        notify(connection, Frame::new(Message::End { id }))?;
    }
    writer.finish()
}

/// Gives a link its target: in its header, or in a GNU record before it when it is longer.
fn append_target<W: Write>(
    writer: &mut tar::Builder<W>,
    header: &mut tar::Header,
    target: &[u8],
) -> io::Result<()> {
    let room = header.as_old().linkname.len();
    if target.len() > room {
        let mut long = tar::Header::new_gnu();
        long.as_gnu_mut().ok_or_else(invalid)?.name[..13].copy_from_slice(b"././@LongLink");
        long.set_entry_type(tar::EntryType::GNULongLink);
        long.set_mode(0o644);
        long.set_uid(0);
        long.set_gid(0);
        long.set_mtime(0);
        long.set_size(target.len() as u64 + 1);
        long.set_cksum();
        writer.append(&long, target.chain(&[0][..]))?;
    }
    header.set_link_name_literal(&target[..target.len().min(room)])
}
