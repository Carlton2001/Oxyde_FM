use crate::systems::archive_workspace::{Rebuild, View};
use crate::systems::file_ops::{
    Announced, FileOpType, FileOperation, FileOperationManager, OpStatus,
};
#[cfg(not(test))]
use crate::systems::file_ops::{Asking, FailedMember, FailedStep};
#[cfg(not(test))]
use crate::systems::kept_handles::HandleRoom;
#[cfg(not(test))]
use crate::utils::archive_limits::ArchiveBudget;
use crate::utils::archive_limits::ArchiveLimits;
use std::collections::HashMap;
#[cfg(test)]
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

#[cfg(test)]
struct ArchiveReader {
    _parents: crate::systems::path_parents::HeldParents,
    input: std::fs::File,
    operation: Arc<Mutex<FileOperation>>,
}
#[cfg(test)]
impl Read for ArchiveReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        FileOperationManager::archive_checkpoint(&self.operation).map_err(std::io::Error::other)?;
        let count = self.input.read(buffer)?;
        FileOperationManager::archive_progress(&self.operation, count as u64);
        Ok(count)
    }
}

pub(in crate::systems) fn compress(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
) -> Result<(), String> {
    crate::systems::archive_recovery::scope(|| {
        op.lock().unwrap().forget_left_out();
        FileOperationManager::with_room(op, || {
            let (sources, destination) = (sources.clone(), destination.clone());
            compress_prepared(op, sources, destination, &mut || Ok(()))
        })?;
        if let Some(destination) = &op.lock().unwrap().destination {
            crate::systems::archive_recovery::published(destination);
            crate::systems::archive_index::forget(destination);
        }
        Ok::<_, String>(())
    })?;
    // Told once the archive is published.
    let told = op.lock().unwrap().without_left_out();
    told
}

pub(in crate::systems) fn compress_prepared(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
    after_plan: &mut dyn FnMut() -> std::io::Result<()>,
) -> Result<(), String> {
    compress_impl(op, sources, destination, after_plan, None, None).map(drop)
}
/// The archive made again from its view.
#[cfg_attr(test, allow(dead_code))]
pub(in crate::systems) struct Rebuilt<'a> {
    pub from: &'a Rebuild<'a>,
    pub view: View<'a>,
    /// The files and folders of the view, which no other may replace.
    pub expected: Option<&'a HashMap<PathBuf, crate::platform::FileIdentity>>,
    /// An item of the view that takes another name in the archive.
    pub rename: Option<(&'a Path, &'a Path)>,
}
/// Returns the new archive, held since it was created.
pub(in crate::systems) fn compress_view(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: PathBuf,
    rebuilt: &Rebuilt<'_>,
) -> Result<std::fs::File, String> {
    let destination = Some(destination);
    let after_plan = &mut || Ok(());
    compress_impl(op, sources, destination, after_plan, Some(rebuilt), None)
}
#[doc(hidden)]
pub fn compress_with_limits_for_tests(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
    limits: ArchiveLimits,
) -> Result<(), String> {
    crate::systems::archive_recovery::scope(|| {
        let after_plan = &mut || Ok(());
        compress_impl(op, sources, destination, after_plan, None, Some(limits)).map(drop)
    })
}
fn compress_impl(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
    after_plan: &mut dyn FnMut() -> std::io::Result<()>,
    rebuilt: Option<&Rebuilt<'_>>,
    _limits: Option<ArchiveLimits>,
) -> Result<std::fs::File, String> {
    let requested = destination.ok_or("Missing archive destination")?;
    let retained = rebuilt.map(|rebuilt| &rebuilt.from.outputs);
    let timing_started = std::time::Instant::now();
    let update_destination = matches!(op.lock().unwrap().op_type, FileOpType::Compress);
    let destination_parents = crate::systems::path_parents::HeldParents::new(&requested)
        .map_err(|error| error.to_string())?;
    let base = destination_parents
        .resolved_path(&requested)
        .map_err(|error| error.to_string())?;
    let (mut target, mut index) = super::free_archive_path(&base, 0);
    #[cfg(not(test))]
    let budget = ArchiveBudget::new(_limits.unwrap_or(if retained.is_some() {
        ArchiveLimits::WORKSPACE
    } else {
        ArchiveLimits::EXTRACTION
    }));
    #[cfg(not(test))]
    let left: std::collections::HashSet<PathBuf> = {
        let locked = op.lock().unwrap();
        locked.sources_left_out().map(Path::to_path_buf).collect()
    };
    #[cfg(not(test))]
    let folder = destination_parents.resolved_directory();
    #[cfg(not(test))]
    let asking = Asking::new(op, folder, None)
        .filter(|_| update_destination && rebuilt.is_none())
        .map(|asking| asking.named_from(&requested));
    #[cfg(not(test))]
    let mut unread = asking.as_ref().map(|asking| {
        |path: &Path, name: &str, error: std::io::Error| {
            let since = std::time::Instant::now();
            let failed = FailedMember {
                step: FailedStep::Compression,
                source: path,
                destination: &requested.join(name),
                reading: true,
                size: 0,
                done: 0,
                others: sources.len() > 1 || !sources.iter().any(|source| source == path),
            };
            let again = asking.again(failed, error, &|| false);
            budget.exclude_wait(since.elapsed());
            again
        }
    });
    #[cfg(not(test))]
    let mut entries = crate::systems::compression_sources::plan_controlled(
        &sources,
        &mut || FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other),
        Some(&budget),
        rebuilt.map_or_else(
            || Arc::new(HandleRoom::counted()),
            |rebuilt| rebuilt.from.room.clone(),
        ),
        (
            &left,
            unread
                .as_mut()
                .map(|unread| unread as crate::systems::compression_sources::Unread<'_>),
        ),
    )
    .map_err(|e| crate::systems::archive_encode::source_failure(e).to_string())?;
    #[cfg(not(test))]
    {
        use crate::systems::compression_sources::{describe, remap, settle};
        let format = crate::utils::archive::ArchiveFormat::from_path(&requested);
        rebuilt
            .map_or(Ok(()), |rebuilt| {
                describe(&mut entries, rebuilt.view, &rebuilt.from.outputs)?;
                rebuilt.rename.map_or(Ok(()), |(source, destination)| {
                    remap(&mut entries, source, destination, budget.limits())
                })
            })
            .and_then(|()| settle(&mut entries, format.is_some_and(|it| it.is_tar())))
            .map_err(|e| e.to_string())?;
    }
    #[cfg(test)]
    let entries = crate::systems::compression_sources::plan(&sources, &mut || {
        FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other)
    })
    .map_err(|error| error.to_string())?;
    if entries.is_empty() && rebuilt.is_none() {
        // The user skipped all of it: there is no archive to write.
        op.lock().unwrap().without_left_out()?;
    }
    let total_bytes = entries.iter().map(|entry| entry.size()).sum();
    log::info!(target: "oxyde::archive_timing", "archive_compress_plan entries={} source_bytes={} wall_s={:.6}", entries.len(), total_bytes, timing_started.elapsed().as_secs_f64());
    after_plan().map_err(|error| error.to_string())?;
    // How much the other formats compress is not known.
    if crate::utils::archive::ArchiveFormat::from_path(&requested)
        == Some(crate::utils::archive::ArchiveFormat::Tar)
    {
        let mut announced = Announced::default();
        let sizes = entries.iter().map(|entry| entry.size());
        sizes.for_each(|size| announced.add(size));
        let folder = destination_parents.resolved_directory();
        FileOperationManager::with_room(op, || {
            announced
                .check(op, folder)
                .map_err(|missing| missing.to_string())
        })?;
    }
    // Created under its final name after planning, so it never lists itself.
    #[cfg_attr(test, allow(unused_mut))]
    let mut output = loop {
        match crate::systems::compression_output::Output::create(&destination_parents, &target) {
            Ok(output) => break output,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                // Each refusal moves past the taken name, from the original one.
                FileOperationManager::archive_checkpoint(op)?;
                (target, index) = super::free_archive_path(&base, index + 1);
            }
            Err(error) => return Err(error.to_string()),
        }
    };
    {
        let mut locked = op.lock().unwrap();
        if update_destination {
            locked.destination = Some(target.clone());
        }
        locked.total_files = entries.len();
        if update_destination {
            locked.total_files += locked.sources_left_out().count();
        }
        locked.total_bytes = total_bytes;
        locked.status = if locked.pause_flag.load(Ordering::Relaxed) {
            OpStatus::Paused
        } else {
            OpStatus::Running
        };
    }
    #[cfg(not(test))]
    let planned = op.lock().unwrap().total_files;
    let encoding_started = std::time::Instant::now();
    #[cfg(not(test))]
    {
        op.lock().unwrap().restart_progress();
        crate::systems::archive_encode::run(
            &requested,
            &entries,
            retained,
            rebuilt.and_then(|rebuilt| rebuilt.expected),
            rebuilt.map_or_else(Vec::new, |rebuilt| {
                rebuilt.view.records.lock().unwrap().comment().to_vec()
            }),
            &mut output.file,
            &budget,
            op,
        )
        .map_err(|e| {
            FileOperationManager::stopped_by(op, destination_parents.resolved_directory(), &e)
        })?;
        if update_destination && op.lock().unwrap().sources_left_out().count() == planned {
            op.lock().unwrap().without_left_out()?;
        }
    }
    #[cfg(test)]
    {
        let file = output.file.try_clone().map_err(|error| error.to_string())?;
        let format = requested
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match format.as_str() {
            "zip" => {
                let mut writer = zip::ZipWriter::new(std::io::BufWriter::new(file));
                let mut buffer = [0u8; 256 * 1024];
                for entry in entries {
                    let path = entry.source.path();
                    let (_source_parents, mut input) =
                        entry.open(retained).map_err(|error| error.to_string())?;
                    let is_dir = entry.source.is_dir();
                    let name = entry.name;
                    FileOperationManager::archive_checkpoint(op)?;
                    op.lock().unwrap().current_file = Some(path.to_string_lossy().into_owned());
                    let level = if op.lock().unwrap().turbo_flag.load(Ordering::Relaxed) {
                        1
                    } else {
                        match op.lock().unwrap().compression_quality.as_str() {
                            "fast" => 1,
                            "best" => 9,
                            _ => 6,
                        }
                    };
                    let options = zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Deflated)
                        .compression_level(Some(level));
                    if is_dir {
                        writer
                            .add_directory(format!("{name}/"), options)
                            .map_err(|error| error.to_string())?;
                    } else {
                        writer
                            .start_file(name, options)
                            .map_err(|error| error.to_string())?;
                        loop {
                            FileOperationManager::archive_checkpoint(op)?;
                            let count =
                                input.read(&mut buffer).map_err(|error| error.to_string())?;
                            if count == 0 {
                                break;
                            }
                            writer
                                .write_all(&buffer[..count])
                                .map_err(|error| error.to_string())?;
                            FileOperationManager::archive_progress(op, count as u64);
                        }
                    }
                    op.lock().unwrap().processed_files += 1;
                }
                writer
                    .finish()
                    .map_err(|error| error.to_string())?
                    .flush()
                    .map_err(|error| error.to_string())?;
            }
            "7z" => {
                let quality = op.lock().unwrap().compression_quality.clone();
                let preset = match quality.as_str() {
                    "fast" => 1,
                    "best" => 9,
                    _ => 6,
                };
                let mut writer =
                    sevenz_rust2::ArchiveWriter::new(file).map_err(|e| e.to_string())?;
                writer.set_content_methods(vec![
                    sevenz_rust2::encoder_options::Lzma2Options::from_level(preset).into(),
                ]);
                for selected in entries {
                    let path = selected.source.path();
                    let (parents, input) =
                        selected.open(retained).map_err(|error| error.to_string())?;
                    let metadata = input.metadata().map_err(|error| error.to_string())?;
                    let is_dir = metadata.is_dir();
                    FileOperationManager::archive_checkpoint(op)?;
                    op.lock().unwrap().current_file = Some(path.to_string_lossy().into_owned());
                    let entry =
                        crate::systems::compression_sources::seven_entry(selected.name, &metadata);
                    if is_dir {
                        writer
                            .push_archive_entry(entry, None::<ArchiveReader>)
                            .map_err(|e| e.to_string())?;
                    } else {
                        let reader = ArchiveReader {
                            _parents: parents,
                            input,
                            operation: op.clone(),
                        };
                        writer
                            .push_archive_entry(entry, Some(reader))
                            .map_err(|e| e.to_string())?;
                    }
                    op.lock().unwrap().processed_files += 1;
                }
                writer.finish().map_err(|e| e.to_string())?;
            }
            "tar" => {
                let mut tar_bytes = tar::Builder::new(std::io::BufWriter::new(file));
                append_tar_entries(op, entries, &mut tar_bytes, retained)?;
                tar_bytes
                    .into_inner()
                    .map_err(|e| e.to_string())?
                    .flush()
                    .map_err(|e| e.to_string())?;
            }
            _ if crate::utils::archive::ArchiveFormat::from_path(&requested)
                .is_some_and(|format| format.is_tar() && format.writable()) =>
            {
                let level = match op.lock().unwrap().compression_quality.as_str() {
                    "fast" => crate::utils::archive_codec::Level::Fast,
                    "best" => crate::utils::archive_codec::Level::Best,
                    _ => crate::utils::archive_codec::Level::Normal,
                };
                // The codec wraps the TAR stream, preserving directories and multiple selections.
                let codec = crate::utils::archive::ArchiveFormat::from_path(&requested)
                    .and_then(crate::utils::archive::ArchiveFormat::tar_codec)
                    .ok_or("Unsupported compression format")?;
                let encoder = crate::utils::archive_codec::encoder(
                    codec,
                    std::io::BufWriter::new(file),
                    level,
                    1,
                )
                .map_err(|e| e.to_string())?;
                let mut writer = tar::Builder::new(encoder);
                append_tar_entries(op, entries, &mut writer, retained)?;
                writer
                    .into_inner()
                    .map_err(|e| e.to_string())?
                    .finish()
                    .and_then(|mut output| output.flush())
                    .map_err(|e| e.to_string())?;
            }
            _ => return Err("Unsupported compression format".into()),
        }
    }
    log::info!(target: "oxyde::archive_timing", "archive_compress_encode wall_s={:.6}", encoding_started.elapsed().as_secs_f64());
    let publication_started = std::time::Instant::now();
    FileOperationManager::archive_checkpoint(op)?;
    output.file.sync_all().map_err(|error| error.to_string())?;
    output
        .keep(&destination_parents)
        .map_err(|error| error.to_string())?;
    let final_target = target;
    let completed = output.file.try_clone().map_err(|e| e.to_string())?;
    FileOperationManager::archive_publication_finished(op);
    if update_destination {
        let parent_unchanged = requested.parent().is_some_and(|parent| {
            std::fs::canonicalize(parent)
                .is_ok_and(|resolved| resolved == destination_parents.resolved_directory())
        });
        let display_path = if parent_unchanged {
            requested.with_file_name(
                final_target
                    .file_name()
                    .ok_or("Archive output has no name")?,
            )
        } else {
            final_target
        };
        // The new archive opens with the password it was made with, under the name
        // it was published as: another archive's password is never touched.
        let secret =
            crate::utils::archive_password::from_context(&op.lock().unwrap().archive_context);
        if let Some(secret) = secret {
            crate::utils::archive_password::remember(&display_path, secret);
        }
        op.lock().unwrap().destination = Some(display_path);
    }
    log::info!(target: "oxyde::archive_timing", "archive_compress_end publication_s={:.6} total_s={:.6}", publication_started.elapsed().as_secs_f64(), timing_started.elapsed().as_secs_f64());
    Ok(completed)
}

#[cfg(test)]
fn append_tar_entries<W: Write>(
    op: &Arc<Mutex<FileOperation>>,
    entries: Vec<crate::systems::compression_sources::Entry>,
    writer: &mut tar::Builder<W>,
    retained: Option<&HashMap<PathBuf, &std::fs::File>>,
) -> Result<(), String> {
    for selected in entries {
        let path = selected.source.path();
        let (parents, input) = selected.open(retained).map_err(|error| error.to_string())?;
        let metadata = input.metadata().map_err(|error| error.to_string())?;
        let name = selected.name;
        let is_dir = metadata.is_dir();
        FileOperationManager::archive_checkpoint(op)?;
        op.lock().unwrap().current_file = Some(path.to_string_lossy().into_owned());
        let mut header = tar::Header::new_gnu();
        header.set_metadata(&metadata);
        if is_dir {
            writer
                .append_data(&mut header, name, std::io::empty())
                .map_err(|e| e.to_string())?;
        } else {
            writer
                .append_data(
                    &mut header,
                    name,
                    ArchiveReader {
                        _parents: parents,
                        input,
                        operation: op.clone(),
                    },
                )
                .map_err(|e| e.to_string())?;
        }
        op.lock().unwrap().processed_files += 1;
    }
    writer.finish().map_err(|e| e.to_string())
}
