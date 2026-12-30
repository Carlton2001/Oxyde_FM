use super::OxydeApp;
use crate::i18n::{I18nContext, Message};
use gpui::*;

impl OxydeApp {
    /// Creation formats: identifier and label, in the order the interface offers them.
    pub(crate) const ARCHIVE_FORMATS: [(&'static str, &'static str); 8] = [
        ("zip", "Zip"),
        ("7z", "7z"),
        ("tar", "Tar"),
        ("zst", "Zst"),
        ("gz", "Gz"),
        ("xz", "Xz"),
        ("bz2", "Bz2"),
        ("lz4", "Lz4"),
    ];

    /// Entry origin was resolved by listing/search workers, never by UI rendering.
    pub(crate) fn file_for_action(
        &self,
        path: &str,
        is_dir: bool,
    ) -> oxyde_platform_api::models::FileEntry {
        let mut found = None;
        for workspace in self.workspaces() {
            workspace.layout.visit_panes(&mut |pane| {
                if found.is_some() {
                    return;
                }
                for tab in &pane.tabs {
                    if let Some(file) = tab.files.iter().find(|file| file.path == path) {
                        found = Some(file.clone());
                        return;
                    }
                }
            });
        }
        found.unwrap_or_else(|| oxyde_platform_api::models::FileEntry {
            path: path.into(),
            is_dir,
            ..Default::default()
        })
    }

    /// [`Self::file_for_action`] for each of `paths`, in one pass over the tabs.
    pub(crate) fn files_for_action(
        &self,
        paths: &[String],
        is_dir: bool,
    ) -> Vec<oxyde_platform_api::models::FileEntry> {
        let mut found: std::collections::HashMap<
            &str,
            Option<oxyde_platform_api::models::FileEntry>,
        > = paths.iter().map(|path| (path.as_str(), None)).collect();
        let mut missing = found.len();
        for workspace in self.workspaces() {
            workspace.layout.visit_panes(&mut |pane| {
                for file in pane.tabs.iter().flat_map(|tab| tab.files.iter()) {
                    if missing == 0 {
                        return;
                    }
                    if let Some(slot @ None) = found.get_mut(file.path.as_str()) {
                        *slot = Some(file.clone());
                        missing -= 1;
                    }
                }
            });
        }
        paths
            .iter()
            .map(|path| {
                found
                    .get(path.as_str())
                    .cloned()
                    .flatten()
                    .unwrap_or_else(|| oxyde_platform_api::models::FileEntry {
                        path: path.clone(),
                        is_dir,
                        ..Default::default()
                    })
            })
            .collect()
    }

    pub(super) fn archive_qualities(&self) -> std::collections::HashMap<String, String> {
        std::collections::HashMap::from([
            ("zip".into(), self.config.zip_quality.clone()),
            ("7z".into(), self.config.seven_zip_quality.clone()),
            ("zst".into(), self.config.zstd_quality.clone()),
            ("gz".into(), self.config.gzip_quality.clone()),
            ("xz".into(), self.config.xz_quality.clone()),
            ("bz2".into(), self.config.bzip2_quality.clone()),
        ])
    }

    pub(super) fn archive_quality_for_path(&self, path: &std::path::Path) -> String {
        let mut archive = self
            .file_for_action(&path.to_string_lossy(), false)
            .archive_path
            .map(|root| root.as_ref().clone());
        for workspace in self.workspaces() {
            workspace.layout.visit_panes(&mut |pane| {
                for tab in &pane.tabs {
                    if let Some(root) = &tab.archive_root {
                        if path.starts_with(root) {
                            archive = Some(root.clone());
                        }
                    }
                }
            });
        }
        let archive = archive.unwrap_or_else(|| path.to_path_buf());
        match archive
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("7z") => self.config.seven_zip_quality.clone(),
            Some("zst") => self.config.zstd_quality.clone(),
            Some("gz") => self.config.gzip_quality.clone(),
            Some("xz") => self.config.xz_quality.clone(),
            Some("bz2") => self.config.bzip2_quality.clone(),
            _ => self.config.zip_quality.clone(),
        }
    }

    pub fn execute_compress_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.state.layout.find_pane(&self.state.active_pane_id) else {
            return;
        };
        let tab = pane.active_tab();
        // Only what the filters show: a hidden selected entry never joins the archive.
        let paths = compression_sources(
            tab.filtered_files()
                .iter()
                .filter(|file| tab.selected_paths.contains(&file.path))
                .cloned(),
        );
        let Some(first) = paths.first() else {
            return;
        };
        let extension = archive_extension(self.default_archive_format());
        let destination = archive_name(
            first,
            tab.files
                .iter()
                .any(|file| file.is_dir && std::path::Path::new(&file.path) == first.as_path()),
            &extension,
        );
        self.begin_rename_with_extension(
            destination.to_string_lossy().into_owned(),
            false,
            false,
            Some(&extension),
            window,
            cx,
        );
        self.archive_creation = Some((paths, extension));
        self.begin_archive_protection(window, cx);
    }

    pub(crate) fn default_archive_format(&self) -> &str {
        match self.config.default_archive_format.as_str() {
            format @ ("7z" | "tar" | "zst" | "gz" | "xz" | "bz2" | "lz4") => format,
            _ => "zip",
        }
    }
    pub(crate) fn set_default_archive_format(&mut self, format: &str, cx: &mut Context<Self>) {
        self.config.default_archive_format = format.into();
        self.save_preferences(cx);
        cx.notify();
    }
    pub(crate) fn select_archive_format(&mut self, format: &str, cx: &mut Context<Self>) {
        let Some((_, extension)) = self.archive_creation.as_mut() else {
            return;
        };
        let next = archive_extension(format);
        self.editing_text = archive_name_for_format(&self.editing_text, extension, &next);
        *extension = next;
        if let Some(input) = &self.editing_view {
            input.update(cx, |input, cx| {
                input.set_content(self.editing_text.clone(), cx)
            });
        }
        self.rename_error = None;
        cx.notify();
    }

    pub fn execute_extract_archive(&mut self, path: String, cx: &mut Context<Self>) {
        let files = self.files_for_action(&self.context_action_paths(&path), false);
        self.queue_extractions(extraction_jobs(files, None), cx);
    }

    /// Extracts the selected archives into a folder the user chooses, each into a folder
    /// of its own as Extract Here makes them.
    pub fn execute_extract_archive_to(
        &mut self,
        path: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let files = self.files_for_action(&self.context_action_paths(&path), false);
        if extraction_jobs(files.clone(), None).is_empty() {
            return;
        }
        let start = self.extraction_start(&path);
        let title = cx.i18n().text(Message::OpExtractToTitle).to_string();
        let accept = cx.i18n().text(Message::OpExtractToAccept).to_string();
        self.choose_folder(title, accept, start, window, cx, move |this, folder, cx| {
            this.queue_extractions(extraction_jobs(files, Some(&folder)), cx);
        });
    }

    /// Extracts archives dropped on `target` there, each into a folder of its own.
    pub(crate) fn extract_archives_into(
        &mut self,
        paths: &[String],
        target: &str,
        cx: &mut Context<Self>,
    ) {
        let files = self.files_for_action(paths, false);
        let folder = oxyde_core::utils::path_text::decode(target);
        self.queue_extractions(extraction_jobs(files, Some(&folder)), cx);
    }

    fn queue_extractions(
        &mut self,
        jobs: Vec<(std::path::PathBuf, std::path::PathBuf)>,
        cx: &mut Context<Self>,
    ) {
        // Extracted together, their folders are selected together.
        let folders: Vec<&std::path::Path> = jobs
            .iter()
            .filter_map(|(_, destination)| destination.parent())
            .collect();
        let created = self.track_created_items(&folders, jobs.len(), false);
        for (source, destination) in jobs {
            self.queue_archive_operation(
                oxyde_fs::systems::file_ops::FileOpType::Extract,
                vec![source],
                destination,
                None,
                created,
                cx,
            );
        }
    }

    /// Where Extract To starts: the other pane's folder when two are shown, the
    /// likeliest target, else the archive's own folder.
    fn extraction_start(&self, archive: &str) -> std::path::PathBuf {
        let archive = oxyde_core::utils::path_text::decode(archive);
        let own = archive.parent().unwrap_or(&archive).to_path_buf();
        let mut folders = Vec::new();
        self.state.layout.visit_panes(&mut |pane| {
            folders.push((pane.id.clone(), pane.active_tab().path.clone()));
        });
        let [first, second] = &folders[..] else {
            return own;
        };
        let other = if first.0 == self.state.active_pane_id {
            &second.1
        } else {
            &first.1
        };
        let real = std::path::Path::new(other).is_absolute()
            && oxyde_core::utils::archive::split_virtual_path(other).is_none();
        if real {
            oxyde_core::utils::path_text::decode(other)
        } else {
            own
        }
    }

    pub(super) fn queue_archive_operation(
        &mut self,
        kind: oxyde_fs::systems::file_ops::FileOpType,
        sources: Vec<std::path::PathBuf>,
        destination: std::path::PathBuf,
        password: Option<oxyde_archive::utils::archive_password::ArchiveSecret>,
        created: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let folder = destination
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let runtime = tokio::runtime::Handle::current();
                handle.update(&mut cx, |this, cx| {
                    let mut operation = oxyde_fs::systems::file_ops::FileOperation::new(
                        kind,
                        sources,
                        Some(destination),
                        None,
                    )
                    .asking_about_failures();
                    operation.compression_quality =
                        this.archive_quality_for_path(operation.destination.as_ref().unwrap());
                    operation.archive_qualities = this.archive_qualities();
                    operation.set_turbo(this.config.default_turbo_mode);
                    operation.archive_context =
                        oxyde_archive::utils::archive_password::context(password);
                    if !this.offers_administrator() {
                        operation = operation.with_the_users_rights();
                    }
                    let id =
                        this.file_ops
                            .queue_operation_on(&runtime, this.history.clone(), operation);
                    this.bind_created_items(created, &id, &folder);
                    this.watch_file_operation(id, cx);
                });
            }
        })
        .detach();
    }
}

/// The proposed archive: a file loses its extension (report.pdf, report.zip), a folder
/// keeps its whole name (v1.2, v1.2.zip).
fn archive_name(first: &std::path::Path, is_dir: bool, extension: &str) -> std::path::PathBuf {
    if is_dir {
        let mut name = first.as_os_str().to_owned();
        name.push(".");
        name.push(extension);
        std::path::PathBuf::from(name)
    } else {
        first.with_extension(extension)
    }
}

fn compression_sources(
    paths: impl IntoIterator<Item = oxyde_platform_api::models::FileEntry>,
) -> Vec<std::path::PathBuf> {
    let mut sources: Vec<_> = paths
        .into_iter()
        .filter(|file| file.archive_path.is_none())
        .map(|file| std::path::PathBuf::from(file.path))
        .collect();
    sources.sort();
    sources
}

/// One job per archive; the volumes of a RAR set make one, from its first volume, into a
/// folder named after the set. That folder goes in `into`, else beside the archive.
fn extraction_jobs(
    paths: Vec<oxyde_platform_api::models::FileEntry>,
    into: Option<&std::path::Path>,
) -> Vec<(std::path::PathBuf, std::path::PathBuf)> {
    let mut seen = std::collections::HashSet::new();
    paths
        .into_iter()
        .filter_map(|file| {
            if !file.is_navigable_archive() {
                return None;
            }
            let source = std::path::PathBuf::from(file.path);
            let parent = into.or(source.parent())?;
            if let Some((first, name)) = oxyde_core::utils::archive_volumes::rar_set_name(&source) {
                let destination = parent.join(name);
                return seen.insert(first.clone()).then_some((first, destination));
            }
            let name = source.file_name().unwrap_or_default().to_string_lossy();
            let stem = oxyde_core::utils::archive::split_compound_tar_suffix(&name)
                .map(|(stem, _)| stem)
                .or_else(|| source.file_stem().and_then(|stem| stem.to_str()))
                .unwrap_or("archive");
            let destination = parent.join(stem);
            Some((source, destination))
        })
        .collect()
}

#[cfg(test)]
#[path = "archives/tests/extraction.rs"]
mod extraction_tests;

/// Creation format identifiers name the TAR compression: `gz` creates `.tar.gz`.
pub(crate) fn archive_extension(format: &str) -> String {
    match format {
        "zip" | "7z" | "tar" => format.into(),
        _ => format!("tar.{format}"),
    }
}

fn archive_name_for_format(name: &str, previous: &str, next: &str) -> String {
    let suffix = format!(".{previous}");
    let stem = if name.to_ascii_lowercase().ends_with(&suffix) {
        &name[..name.len() - suffix.len()]
    } else {
        name
    };
    format!("{stem}.{next}")
}
#[cfg(test)]
#[path = "archives/tests/creation.rs"]
mod creation_tests;
