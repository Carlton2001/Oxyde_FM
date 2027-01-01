//! Display conventions for the supported languages. File data remains numeric.
use chrono::{DateTime, Local, NaiveDateTime};
pub use oxyde_config::models::preferences::DateFormat;
use oxyde_config::models::preferences::Language;
pub struct DateFormatPreference(pub DateFormat);
#[cfg(test)]
#[path = "format/tests/administrator.rs"]
mod administrator_tests;
#[cfg(test)]
#[path = "format/tests/counts.rs"]
mod counts_tests;
mod disks;
#[cfg(test)]
#[path = "format/tests/files_not_given.rs"]
mod files_not_given_tests;
#[cfg(test)]
#[path = "format/tests/input.rs"]
mod input_tests;
mod path_breaks;
pub mod permissions;
mod system_errors;
mod volume_names;
pub use disks::{disk_description, physical_disk};
pub(crate) use path_breaks::breakable_paths;
pub(crate) use system_errors::message as system_error;
pub use volume_names::{given_volume_name, VolumeNames};
#[cfg(test)]
#[path = "format/tests/space.rs"]
mod space_tests;
#[cfg(test)]
#[path = "format/tests/transfer_collision.rs"]
mod transfer_collision_tests;
impl gpui::Global for DateFormatPreference {}

/// `kind` is `DriveInfo::drive_type`: without a disc, a CD drive has no name of its own.
pub fn drive_label(kind: &str, label: &str, path: &str, i18n: &crate::i18n::I18n) -> String {
    // A root keeps its separator: `/` would otherwise name nothing.
    let path = Some(path.trim_end_matches(['/', '\\']))
        .filter(|path| !path.is_empty())
        .unwrap_or(path);
    if label.is_empty() || label == "Local Disk" {
        let mut args = crate::i18n::FluentArgs::new();
        args.set("drive", path);
        let unnamed = if kind == "cdrom" {
            crate::i18n::Message::DiscDrive
        } else {
            crate::i18n::Message::LocalDrive
        };
        i18n.text_with_args(unnamed, &args).to_string()
    } else if cfg!(target_os = "windows") {
        format!("{label} ({path})")
    } else {
        // Linux file managers name volumes alone; the drive tooltip shows the path.
        label.to_string()
    }
}
/// A drive's display name: the one the user gave it in Oxyde, else the system's.
pub fn drive_name(drive: &oxyde_platform_api::models::DriveInfo, cx: &gpui::App) -> String {
    use crate::i18n::I18nContext;
    match given_volume_name(drive.volume_id.as_deref(), cx) {
        Some(name) => name.to_string(),
        None => system_drive_name(drive, cx.i18n()),
    }
}

/// The name the system gives a drive. Linux names a volume without label by its size, as
/// Nautilus.
pub fn system_drive_name(
    drive: &oxyde_platform_api::models::DriveInfo,
    i18n: &crate::i18n::I18n,
) -> String {
    // A phone has no letter to show beside its name.
    if drive.drive_type == crate::platform::PORTABLE_DRIVE {
        drive.label.clone()
    } else if cfg!(target_os = "windows") || !drive.label.is_empty() || drive.volume_bytes == 0 {
        drive_label(&drive.drive_type, &drive.label, &drive.path, i18n)
    } else {
        unlabeled_volume(drive.volume_bytes, i18n)
    }
}

/// « Volume de 487 Go »: a filesystem without label, mounted or not.
pub fn unlabeled_volume(bytes: u64, i18n: &crate::i18n::I18n) -> String {
    let mut args = crate::i18n::FluentArgs::new();
    args.set("size", format_size(bytes, false, false, i18n.language()));
    i18n.text_with_args(crate::i18n::Message::UnlabeledVolume, &args)
        .to_string()
}

pub fn date_format(cx: &gpui::App) -> DateFormat {
    cx.global::<DateFormatPreference>().0
}

pub fn format_number(number: u64, language: Language) -> String {
    let digits = number.to_string();
    let separator = match language {
        Language::French => '\u{202f}',
        Language::English => ',',
        Language::German | Language::Spanish | Language::Italian => '.',
    };
    let mut result = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            result.push(separator);
        }
        result.push(ch);
    }
    result
}

/// A size typed in units of 1024^`unit` bytes, with a comma or a dot; empty gives `None`.
pub(crate) fn size_in_bytes(value: &str, unit: usize) -> Result<Option<u64>, ()> {
    let value = value.trim().replace(',', ".");
    if value.is_empty() {
        return Ok(None);
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((&value, ""));
    // Digits only: `parse` would also take a sign.
    if !whole
        .bytes()
        .chain(fraction.bytes())
        .all(|byte| byte.is_ascii_digit())
    {
        return Err(());
    }
    let multiplier = 1024u128.checked_pow(unit as u32).ok_or(())?;
    let whole = whole
        .parse::<u128>()
        .map_err(|_| ())?
        .checked_mul(multiplier)
        .ok_or(())?;
    let fraction = if fraction.is_empty() {
        0
    } else {
        let denominator = 10u128.checked_pow(fraction.len() as u32).ok_or(())?;
        fraction
            .parse::<u128>()
            .map_err(|_| ())?
            .checked_mul(multiplier)
            .ok_or(())?
            / denominator
    };
    whole
        .checked_add(fraction)
        .and_then(|v| u64::try_from(v).ok())
        .map(Some)
        .ok_or(())
}

/// What a folder holds in all, as « 12 files, 3 folders ».
pub(crate) fn format_counts(
    files: u64,
    folders: u64,
    i18n: &crate::i18n::I18n,
) -> gpui::SharedString {
    let mut args = crate::i18n::FluentArgs::new();
    args.set("files", format_number(files, i18n.language()));
    args.set("folders", format_number(folders, i18n.language()));
    args.set("file_count", files);
    args.set("folder_count", folders);
    i18n.text_with_args(crate::i18n::Message::PropertiesCounts, &args)
}

/// Byte units by power of 1024, as sizes are shown.
pub fn size_units(language: Language) -> [&'static str; 7] {
    match language {
        Language::French => ["o", "Ko", "Mo", "Go", "To", "Po", "Eo"],
        _ => ["B", "KB", "MB", "GB", "TB", "PB", "EB"],
    }
}

pub fn format_size(bytes: u64, is_dir: bool, is_calculated: bool, language: Language) -> String {
    if is_dir && !is_calculated {
        return String::new();
    }
    let units = size_units(language);
    let mut unit = 0;
    let mut divisor = 1u128;
    while unit < units.len() - 1 && u128::from(bytes) >= divisor * 1024 {
        unit += 1;
        divisor *= 1024;
    }
    if unit == 0 {
        return format!("{} {}", format_number(bytes, language), units[0]);
    }
    let mut tenths = (u128::from(bytes) * 10 + divisor / 2) / divisor;
    if tenths >= 10240 && unit < units.len() - 1 {
        unit += 1;
        divisor *= 1024;
        tenths = (u128::from(bytes) * 10 + divisor / 2) / divisor;
    }
    let decimal = match language {
        Language::French | Language::German | Language::Spanish | Language::Italian => ',',
        Language::English => '.',
    };
    format!(
        "{}{decimal}{} {}",
        format_number((tenths / 10) as u64, language),
        tenths % 10,
        units[unit]
    )
}

pub fn format_date(timestamp_ms: u64, format: DateFormat) -> String {
    if timestamp_ms == 0 {
        return "–".into();
    }
    i64::try_from(timestamp_ms)
        .ok()
        .and_then(DateTime::from_timestamp_millis)
        .map(|date| format_datetime(date.with_timezone(&Local).naive_local(), format))
        .unwrap_or_else(|| "–".into())
}

/// The day alone, in the chosen format.
pub fn date_pattern(format: DateFormat) -> &'static str {
    match format {
        DateFormat::European => "%d/%m/%Y",
        DateFormat::Us => "%m/%d/%Y",
        DateFormat::Iso => "%Y-%m-%d",
    }
}

/// A day typed in the chosen format, or as ISO 8601 whatever the format.
pub fn parse_day(text: &str, format: DateFormat) -> Option<chrono::NaiveDate> {
    let text = text.trim();
    use chrono::Datelike;
    chrono::NaiveDate::parse_from_str(text, date_pattern(format))
        .or_else(|_| chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d"))
        .ok()
        // A year of one or two digits is no year 26: the year is typed whole.
        .filter(|day| day.year() >= 1000)
}

fn format_datetime(date: NaiveDateTime, format: DateFormat) -> String {
    let pattern = match format {
        DateFormat::European => "%d/%m/%Y %H:%M:%S",
        DateFormat::Us => "%m/%d/%Y %H:%M:%S",
        DateFormat::Iso => "%Y-%m-%d %H:%M:%S",
    };
    date.format(pattern).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_delete_receipts_explain_completed_and_unconfirmed_errors_in_all_languages() {
        use crate::i18n::{I18n, Message};
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = I18n::for_language(language);
            for (completed, key) in [
                (true, Message::ShellDeleteCompletedError),
                (false, Message::ShellDeleteUnconfirmed),
            ] {
                let failure = oxyde_core::models::error::ShellDeleteFailure {
                    completed,
                    path: "C:/école/空".into(),
                    detail: "late native failure".into(),
                };
                for detail in [
                    failure.to_string(),
                    format!("TrashError({:?})", failure.to_string()),
                ] {
                    let displayed = error_detail(&detail, &i18n);
                    assert_eq!(displayed, i18n.text(key).to_string());
                    assert!(!displayed.contains("Shell deletion ["));
                    assert!(!displayed.contains("late native failure"));
                    assert!(displayed.len() > 100);
                }
            }
        }
    }
    #[test]
    fn a_deletion_says_that_the_item_is_not_in_the_bin_or_that_its_name_is_refused() {
        use crate::i18n::{FluentArgs, I18n, Message};
        use oxyde_core::models::error::{
            ShellDeleteFailure, NOT_IN_USERS_BIN, SHELL_NAME_UNADDRESSABLE,
        };
        let i18n = I18n::for_language(Language::French);
        let told = |completed, reason: &str| {
            let failure = ShellDeleteFailure {
                completed,
                path: r"C:\dossier\notes.".into(),
                detail: format!(r"{reason}: C:\dossier\notes."),
            };
            error_detail(&failure.to_string(), &i18n)
        };
        assert_eq!(
            told(true, NOT_IN_USERS_BIN),
            i18n.text(Message::ShellDeleteNotInBin).to_string()
        );
        let mut args = FluentArgs::new();
        args.set("path", display_paths(r"C:\dossier\notes."));
        assert_eq!(
            told(false, SHELL_NAME_UNADDRESSABLE),
            i18n.text_with_args(Message::ShellNameUnaddressable, &args)
                .to_string()
        );
    }
    #[test]
    fn shell_delete_refusals_name_the_cause_in_all_languages() {
        use crate::i18n::{I18n, Message};
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = I18n::for_language(language);
            for (code, key) in [
                ("80270027", Message::ShellDeleteInUse),
                ("80270028", Message::ShellDeleteInUse),
                ("80270021", Message::ShellDeleteAccessDenied),
                ("80123456", Message::ShellDeleteUnconfirmed),
            ] {
                let failure = oxyde_core::models::error::ShellDeleteFailure {
                    completed: false,
                    path: "C:/tmp/a".into(),
                    detail: format!(
                        "Windows did not confirm deletion of the selected item (0x{code})"
                    ),
                };
                assert_eq!(
                    error_detail(&failure.to_string(), &i18n),
                    i18n.text(key).to_string()
                );
            }
            // Said by the administrator side.
            for (code, key) in [
                (32, Message::ShellDeleteInUse),
                (5, Message::ShellDeleteAccessDenied),
                (1117, Message::ShellDeleteUnconfirmed),
            ] {
                let failure = oxyde_core::models::error::ShellDeleteFailure {
                    completed: false,
                    path: "C:/tmp/a".into(),
                    detail: format!("refused (os error {code})"),
                };
                assert_eq!(
                    error_detail(&failure.to_string(), &i18n),
                    i18n.text(key).to_string()
                );
            }
        }
    }
    #[test]
    fn system_delete_refusals_for_lack_of_rights_are_named_in_all_languages() {
        use crate::i18n::{I18n, Message};
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = I18n::for_language(language);
            let first = oxyde_core::models::error::DeleteAccessDenied {
                path: "/srv/a".into(),
            }
            .to_string();
            let expected = i18n.text(Message::ShellDeleteAccessDenied).to_string();
            assert_eq!(error_detail(&first, &i18n), expected);
            let batch = oxyde_core::models::error::DeleteBatchFailure::summarize(
                5,
                vec![("/srv/a".into(), first), ("/srv/b".into(), "second".into())],
            )
            .unwrap_err();
            let displayed = error_detail(&batch, &i18n);
            assert!(
                displayed.ends_with(&expected)
                    && !displayed.contains("Delete refused [")
                    && !displayed.contains("names"),
                "{displayed}"
            );
        }
    }
    #[test]
    fn delete_batch_failures_summarize_counts_and_translate_the_first_cause() {
        use crate::i18n::{I18n, Message};
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = I18n::for_language(language);
            let first = oxyde_core::models::error::ShellDeleteFailure {
                completed: false,
                path: "C:/tmp/a".into(),
                detail: "locked".into(),
            }
            .to_string();
            let detail = oxyde_core::models::error::DeleteBatchFailure::summarize(
                120,
                [first, "second".into(), "third".into()]
                    .map(|failure| ("C:/tmp/a".into(), failure))
                    .into(),
            )
            .unwrap_err();
            let displayed = error_detail(&detail, &i18n);
            assert!(
                displayed.contains('3') && displayed.contains("120"),
                "{displayed}"
            );
            assert!(displayed.contains(&i18n.text(Message::ShellDeleteUnconfirmed).to_string()));
            assert!(!displayed.contains("not deleted: {") && !displayed.contains("{$"));
        }
    }
    #[test]
    fn archive_listing_failures_are_clear_and_distinct_from_file_size_in_all_languages() {
        use crate::i18n::{I18n, Message};
        use oxyde_core::models::error::ArchiveListingFailure;
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = I18n::for_language(language);
            for failure in [
                ArchiveListingFailure::MetadataLimit,
                ArchiveListingFailure::WorkerFailed,
            ] {
                let backend_error =
                    oxyde_core::models::CommandError::ArchiveError(failure.to_string());
                assert!(
                    matches!(crate::errors::path_load_status(&backend_error), crate::workspace::TabLoadStatus::ArchiveListing(actual) if actual==failure)
                );
                let displayed = error_detail(&format!("Archive Error: {failure}"), &i18n);
                assert!(
                    !displayed.contains("Archive listing failed")
                        && !displayed.contains("{$")
                        && !displayed.contains("[archive-listing-"),
                    "{displayed}"
                );
                assert!(displayed.len() > 100);
                match failure {
                    ArchiveListingFailure::MetadataLimit => assert!(displayed.contains("32")),
                    ArchiveListingFailure::WorkerFailed => assert_eq!(
                        displayed,
                        i18n.text(Message::ArchiveListingWorkerFailed).to_string()
                    ),
                }
            }
        }
    }
    #[test]
    fn delete_history_failures_are_translated_in_every_language() {
        use crate::i18n::{I18n, Message};
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = I18n::for_language(language);
            for (changed, key) in [
                (true, Message::HistoryDeleteChanged),
                (false, Message::HistoryDeleteUnverified),
            ] {
                let failure = oxyde_core::models::error::HistoryDeleteFailure {
                    changed,
                    path: "C:/école/空".into(),
                };
                let detail = format!("TrashError({:?})", failure.to_string());
                let displayed = error_detail(&detail, &i18n);
                assert_eq!(displayed, i18n.text(key).to_string());
                assert!(!displayed.contains("Delete history ["));
                assert!(displayed.len() > 100);
            }
        }
    }
    #[test]
    fn trash_restore_failures_are_clear_in_every_language() {
        use crate::i18n::{I18n, Message};
        use oxyde_core::models::error::{TrashRestoreFailure, TrashRestoreIssue};
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = I18n::for_language(language);
            for (issue, key) in [
                (TrashRestoreIssue::Ambiguous, Message::TrashRestoreAmbiguous),
                (TrashRestoreIssue::Changed, Message::TrashRestoreChanged),
                (TrashRestoreIssue::Conflict, Message::TrashRestoreConflict),
                (
                    TrashRestoreIssue::Unavailable,
                    Message::TrashRestoreUnavailable,
                ),
            ] {
                let error = TrashRestoreFailure {
                    issue,
                    path: "C:/école/空".into(),
                    detail: "Native operation failed".into(),
                };
                for detail in [
                    error.to_string(),
                    format!("TrashError({:?})", error.to_string()),
                ] {
                    let displayed = error_detail(&detail, &i18n);
                    assert_eq!(displayed, i18n.text(key).to_string());
                    assert!(!displayed.contains("Trash restore ["));
                    assert!(!displayed.starts_with('['));
                    assert!(displayed.len() > 100);
                }
            }
            assert_eq!(
                error_detail("Unrelated trash error", &i18n),
                "Unrelated trash error"
            );
        }
    }
    #[test]
    fn source_and_link_failures_are_explained_in_all_languages() {
        use crate::i18n::{I18n, Message};
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = I18n::for_language(language);
            for (changed, key) in [
                (true, Message::TransferSourceChanged),
                (false, Message::TransferSourceUnverified),
            ] {
                let failure = oxyde_core::models::error::SourceSelectionFailure {
                    changed,
                    special: false,
                    path: "C:/écriture/空".into(),
                };
                let detail = format!("Cannot copy source: {failure}");
                let displayed = error_detail(&detail, &i18n);
                assert_eq!(displayed, i18n.text(key).to_string());
                assert!(!displayed.contains("Source selection ["));
                assert!(!displayed.starts_with('['));
            }
            use oxyde_core::models::error::{
                ARCHIVE_READ_ONLY, COPY_TARGET_NOT_REPLACEABLE, LINKS_NOT_HELD, LINK_RIGHT_MISSING,
                MEMBER_DAMAGED,
            };
            for (cause, key) in [
                (ARCHIVE_READ_ONLY, Message::ArchiveReadOnly),
                (
                    COPY_TARGET_NOT_REPLACEABLE,
                    Message::TransferTargetNotReplaceable,
                ),
                (LINKS_NOT_HELD, Message::TransferLinksNotHeld),
                (MEMBER_DAMAGED, Message::TransferMemberDamaged),
                (LINK_RIGHT_MISSING, Message::TransferLinkRightMissing),
            ] {
                let detail = format!("Cannot create link: {cause}");
                assert_eq!(error_detail(&detail, &i18n), i18n.text(key).to_string());
            }
            let unrelated = "File missing: source selection.txt";
            assert_eq!(error_detail(unrelated, &i18n), unrelated);
        }
    }

    #[test]
    fn archive_source_conflicts_are_translated_in_all_languages() {
        for (language, expected) in [
            (Language::French, "L’archive a changé"),
            (Language::English, "The archive changed"),
            (Language::German, "Das Archiv wurde"),
            (Language::Spanish, "El archivo comprimido cambió"),
            (Language::Italian, "L’archivio è cambiato"),
        ] {
            let i18n = crate::i18n::I18n::for_language(language);
            let detail = format!(
                "Archive Error: {}",
                oxyde_core::models::error::ArchiveSourceConflict
            );
            let displayed = error_detail(&detail, &i18n);
            assert!(displayed.starts_with(expected), "{displayed}");
            assert!(!displayed.contains(oxyde_core::models::error::ArchiveSourceConflict::MARKER));
            let unrelated = format!(
                "File missing: report {}.zip",
                oxyde_core::models::error::ArchiveSourceConflict::MARKER
            );
            assert_eq!(error_detail(&unrelated, &i18n), unrelated);
        }
    }
    #[test]
    fn archive_failures_display_localized_thresholds_in_all_languages() {
        use oxyde_core::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = crate::i18n::I18n::for_language(language);
            for (kind, limit, expected) in [
                (
                    ArchiveLimitKind::Bytes,
                    256 * 1024 * 1024,
                    format_size(256 * 1024 * 1024, false, true, language),
                ),
                (
                    ArchiveLimitKind::Entries,
                    100_000,
                    format_number(100_000, language),
                ),
                (
                    ArchiveLimitKind::OpenFiles,
                    200_000,
                    format_number(200_000, language),
                ),
                (ArchiveLimitKind::Depth, 64, "64".into()),
                (
                    ArchiveLimitKind::SourceBytes,
                    64 * 1024 * 1024 * 1024,
                    format_size(64 * 1024 * 1024 * 1024, false, true, language),
                ),
                (
                    ArchiveLimitKind::EncodedBytes,
                    64 * 1024 * 1024,
                    format_size(64 * 1024 * 1024, false, true, language),
                ),
                (ArchiveLimitKind::Seconds, 120, "2".into()),
                (
                    ArchiveLimitKind::LinkTargets,
                    16 * 1024 * 1024,
                    format_size(16 * 1024 * 1024, false, true, language),
                ),
                (
                    ArchiveLimitKind::Decoded,
                    8 * 1024 * 1024 * 1024,
                    format_size(8 * 1024 * 1024 * 1024, false, true, language),
                ),
            ] {
                let wrapped = format!("Archive Error: {}", ArchiveLimitFailure { kind, limit });
                let displayed = error_detail(&wrapped, &i18n);
                assert!(displayed.contains(&expected), "{displayed}");
                assert!(
                    !displayed.contains("Archive Error")
                        && !displayed.contains("Archive limit exceeded"),
                    "{displayed}"
                );
                assert!(
                    !displayed.contains("[archive-limit-") && !displayed.contains("{$"),
                    "{displayed}"
                );
            }
            assert_eq!(
                error_detail("Unrelated IO error", &i18n),
                "Unrelated IO error"
            );
        }
    }
    #[test]
    fn archive_recovery_and_processing_errors_are_localized_without_worker_details() {
        use crate::i18n::Message;
        use oxyde_core::models::error::{ArchiveProcessingFailure, ArchiveRecoveryFailure};
        for language in [
            Language::French,
            Language::English,
            Language::German,
            Language::Spanish,
            Language::Italian,
        ] {
            let i18n = crate::i18n::I18n::for_language(language);
            let path = "C:/école/{$literal}/archive-backup";
            for completed in [false, true] {
                let error = ArchiveRecoveryFailure {
                    completed,
                    locations: vec![path.into()],
                    omitted: 2,
                    cause: ArchiveProcessingFailure.to_string(),
                };
                let text = error_detail(&format!("Archive Error: {error}"), &i18n);
                assert!(text.contains(path));
                assert!(text.contains('2'));
                assert!(
                    !text.contains("[archive-recovery]")
                        && !text.contains("[archive-worker-failed]")
                        && !text.contains("archive-recovery-")
                );
                assert!(text.contains(i18n.text(Message::ArchiveProcessingFailed).as_ref()));
            }
        }
    }
    #[test]
    fn numbers_sizes_and_boundaries_follow_language() {
        assert_eq!(
            format_number(u64::MAX, Language::English),
            "18,446,744,073,709,551,615"
        );
        assert_eq!(
            format_number(1234567, Language::French),
            "1\u{202f}234\u{202f}567"
        );
        assert_eq!(format_size(1536, false, false, Language::French), "1,5 Ko");
        assert_eq!(format_size(1536, false, false, Language::English), "1.5 KB");
        for language in [Language::German, Language::Spanish, Language::Italian] {
            assert_eq!(format_number(1234567, language), "1.234.567");
            assert_eq!(format_size(1536, false, false, language), "1,5 KB");
            assert_eq!(format_size(1023, false, false, language), "1.023 B");
            assert_eq!(format_size(1048575, false, false, language), "1,0 MB");
        }
        assert_eq!(format_size(0, false, false, Language::English), "0 B");
        assert_eq!(
            format_size(1023, false, false, Language::French),
            "1\u{202f}023 o"
        );
        assert_eq!(
            format_size(1048575, false, false, Language::English),
            "1.0 MB"
        );
        assert_eq!(
            format_size(u64::MAX, false, false, Language::English),
            "16.0 EB"
        );
        assert_eq!(format_size(99, true, false, Language::French), "");
        assert_eq!(format_size(0, true, true, Language::French), "0 o");
    }
    #[test]
    fn date_order_is_localized_without_changing_the_clock() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 9, 28)
            .unwrap()
            .and_hms_opt(13, 5, 7)
            .unwrap();
        assert_eq!(
            format_datetime(date, DateFormat::European),
            "28/09/2026 13:05:07"
        );
        assert_eq!(format_datetime(date, DateFormat::Us), "09/28/2026 13:05:07");
        assert_eq!(
            format_datetime(date, DateFormat::Iso),
            "2026-09-28 13:05:07"
        );
        assert_eq!(format_date(0, DateFormat::European), "–");
        assert_eq!(format_date(u64::MAX, DateFormat::Us), "–");
    }

    #[test]
    fn drive_labels_translate_system_defaults_and_preserve_volume_names() {
        for (language, expected, disc) in [
            (Language::French, "Disque local", "Lecteur CD/DVD (D:)"),
            (Language::English, "Local Disk", "CD/DVD Drive (D:)"),
            (
                Language::German,
                "Lokaler Datenträger",
                "CD/DVD-Laufwerk (D:)",
            ),
            (Language::Spanish, "Disco local", "Unidad de CD/DVD (D:)"),
            (Language::Italian, "Disco locale", "Unità CD/DVD (D:)"),
        ] {
            let i18n = crate::i18n::I18n::for_language(language);
            for label in ["", "Local Disk"] {
                let displayed = drive_label("fixed", label, "C:\\", &i18n);
                assert!(displayed.starts_with(expected));
                assert!(displayed.contains("C:"));
                assert!(!displayed.contains('\\'));
                assert!(!displayed.contains("[local-drive]"));
                let empty = drive_label("cdrom", label, "D:\\", &i18n);
                let plain = empty.replace(['\u{2068}', '\u{2069}'], "");
                assert_eq!(plain, disc);
            }
            assert_eq!(
                drive_label("cdrom", "Mes données", "D:\\", &i18n),
                if cfg!(windows) {
                    "Mes données (D:)"
                } else {
                    "Mes données"
                }
            );
            #[cfg(not(windows))]
            assert_eq!(drive_label("fixed", "Root", "/", &i18n), "Root");
        }
    }
}

/// Resolve archive limits at render time, including stored operation failures.
/// The name shown for an entry; one that is not UTF-8 is marked as GLib marks it.
pub fn entry_name(
    file: &oxyde_platform_api::models::FileEntry,
    i18n: &crate::i18n::I18n,
) -> String {
    if !file.has_invalid_name() {
        return file.name.clone();
    }
    let mut args = crate::i18n::FluentArgs::new();
    args.set("name", file.name.clone());
    i18n.text_with_args(crate::i18n::Message::InvalidEncodingName, &args)
        .to_string()
}

/// Whether a recovery cause is one the notice can name rather than a raw system message.
pub(crate) fn recovery_cause_is_explained(cause: &str) -> bool {
    use oxyde_core::models::error::*;
    ArchiveLimitFailure::from_message(cause).is_some()
        || ArchiveProcessingFailure::from_message(cause)
        || ArchiveUnverified::from_message(cause)
        || ArchiveSourceConflict::from_message(cause)
        || ArchivePasswordFailure::from_message(cause).is_some()
        || SourceSelectionFailure::from_message(cause).is_some()
        || cause.contains(DESTINATION_CHANGED)
}

/// Why a format failed, in the interface's language.
pub fn format_failure(
    failure: &oxyde_platform_api::commands::volume_format::FormatFailure,
    i18n: &crate::i18n::I18n,
) -> String {
    use crate::i18n::Message;
    use oxyde_platform_api::commands::volume_format::FormatFailure;
    let message = match failure {
        FormatFailure::Busy(programs) if !programs.is_empty() => {
            let mut args = crate::i18n::FluentArgs::new();
            args.set("applications", programs.join(", "));
            return format!(
                "{} {}",
                i18n.text(Message::FormatFailureBusy),
                i18n.text_with_args(Message::DriveHolders, &args)
            );
        }
        FormatFailure::Busy(_) => Message::FormatFailureBusy,
        FormatFailure::Capacity { usable, total } => {
            let mut args = crate::i18n::FluentArgs::new();
            args.set("usable", format_size(*usable, false, true, i18n.language()));
            args.set("total", format_size(*total, false, true, i18n.language()));
            return i18n
                .text_with_args(Message::FormatFailureCapacity, &args)
                .to_string();
        }
        FormatFailure::WriteProtected => Message::FormatFailureWriteProtected,
        FormatFailure::NoMedia => Message::FormatFailureNoMedia,
        FormatFailure::AccessDenied => Message::FormatFailureAccessDenied,
        FormatFailure::Replaced => Message::FormatFailureReplaced,
        FormatFailure::Size => Message::FormatFailureSize,
        FormatFailure::Label => Message::FormatFailureLabel,
        FormatFailure::Cancelled => Message::OpsCancelled,
        FormatFailure::Other(detail) => return detail.clone(),
    };
    i18n.text(message).to_string()
}

/// How many items a deletion left in place.
pub fn items_not_deleted(
    batch: &oxyde_core::models::error::DeleteBatchFailure,
    i18n: &crate::i18n::I18n,
) -> gpui::SharedString {
    use crate::i18n::{FluentArgs, Message};
    let failed = format_number(batch.failed as u64, i18n.language());
    let mut args = FluentArgs::new();
    match batch.total {
        Some(total) => {
            args.set("failed", failed);
            args.set("total", format_number(total as u64, i18n.language()));
            i18n.text_with_args(Message::DeleteBatchFailed, &args)
        }
        None => {
            args.set("count", batch.failed);
            args.set("number", failed);
            i18n.text_with_args(Message::DeleteItemsLeft, &args)
        }
    }
}

/// How many links and special files of an archive were not created, then each cause, with
/// what the user skipped meanwhile.
fn members_left(
    left: &oxyde_core::models::error::FilesNotGiven,
    i18n: &crate::i18n::I18n,
) -> (gpui::SharedString, String) {
    use crate::i18n::Message;
    use oxyde_core::models::error::MemberLeft;
    let counted =
        |message, count: usize| i18n.text_with_args(message, &counted_args(count, i18n.language()));
    let mut causes: Vec<String> = left
        .archived
        .iter()
        .map(|(cause, count)| {
            let message = match cause {
                MemberLeft::Outside => Message::ArchiveLeftOutside,
                MemberLeft::Unreadable => Message::ArchiveLeftUnreadable,
                MemberLeft::NoOriginal => Message::ArchiveLeftNoOriginal,
                MemberLeft::NameTaken => Message::ArchiveLeftNameTaken,
                MemberLeft::RightMissing => Message::ArchiveLeftRightMissing,
                MemberLeft::NotHeld => Message::ArchiveLeftNotHeld,
                MemberLeft::TooLong => Message::ArchiveLeftTooLong,
                MemberLeft::Special => Message::ArchiveLeftSpecial,
                MemberLeft::NoReturn => Message::ArchiveLeftNoReturn,
                MemberLeft::Protected => Message::ArchiveLeftProtected,
                MemberLeft::Damaged => Message::ArchiveLeftDamaged,
            };
            counted(message, *count).to_string()
        })
        .collect();
    let archived = left.archived.iter().map(|(_, count)| count).sum();
    let skipped = left.failed.saturating_sub(archived);
    if skipped > 0 {
        causes.push(counted(Message::ItemsSkipped, skipped).to_string());
        causes.push(error_detail(&left.first, i18n));
    }
    (
        counted(Message::ArchiveLeft, left.failed),
        causes.join("\n"),
    )
}

fn counted_args(count: usize, language: crate::i18n::Language) -> crate::i18n::FluentArgs<'static> {
    let mut args = crate::i18n::FluentArgs::new();
    args.set("count", count);
    args.set("number", format_number(count as u64, language));
    args
}

/// How many files a phone or a camera did not give, or the user skipped, then why. Also that
/// the files of a damaged archive are not verified.
pub fn files_not_given(
    left: &oxyde_core::models::error::FilesNotGiven,
    i18n: &crate::i18n::I18n,
) -> (gpui::SharedString, String) {
    use crate::i18n::Message;
    if !left.unverified {
        return items_left(left, i18n);
    }
    let unverified = i18n.text(Message::ArchiveUnverified);
    let damaged = i18n.text(Message::ArchiveUnverifiedCause);
    if left.failed == 0 {
        return (unverified, damaged.to_string());
    }
    let (heading, cause) = items_left(left, i18n);
    (heading, format!("{cause}\n{unverified}\n{damaged}"))
}

fn items_left(
    left: &oxyde_core::models::error::FilesNotGiven,
    i18n: &crate::i18n::I18n,
) -> (gpui::SharedString, String) {
    use crate::i18n::Message;
    if !left.archived.is_empty() {
        return members_left(left, i18n);
    }
    let mut args = counted_args(left.failed, i18n.language());
    args.set("total", format_number(left.total as u64, i18n.language()));
    let cause = if left
        .first
        .contains(oxyde_core::models::error::DEVICE_CONVERSION)
    {
        i18n.text(Message::DeviceConversionAdvice).to_string()
    } else {
        error_detail(&left.first, i18n)
    };
    let heading = if left.skipped {
        Message::ItemsSkipped
    } else {
        Message::FilesNotGiven
    };
    (i18n.text_with_args(heading, &args), cause)
}

/// What a transfer needs, what its volume has left, then what is missing.
pub fn space_amounts(
    amounts: oxyde_core::models::error::SpaceAmounts,
    i18n: &crate::i18n::I18n,
) -> SpaceLines {
    use crate::i18n::{FluentArgs, Message};
    let line = |message, bytes| {
        let mut args = FluentArgs::new();
        args.set("size", format_size(bytes, false, true, i18n.language()));
        i18n.text_with_args(message, &args)
    };
    let promised = (amounts.promised > 0).then_some(amounts.promised);
    SpaceLines {
        needed: line(Message::SpaceNeeded, amounts.needed),
        promised: promised.map(|bytes| line(Message::SpacePromised, bytes)),
        free: line(Message::SpaceFree, amounts.free),
        missing: line(Message::SpaceMissing, amounts.missing()),
    }
}

pub struct SpaceLines {
    pub needed: gpui::SharedString,
    /// Told only when other operations write there.
    pub promised: Option<gpui::SharedString>,
    pub free: gpui::SharedString,
    pub missing: gpui::SharedString,
}

/// That a deletion would leave no copy of `paths`.
pub(crate) fn no_copy_left(
    paths: &[impl AsRef<str>],
    i18n: &crate::i18n::I18n,
) -> gpui::SharedString {
    let name = paths
        .first()
        .and_then(|path| std::path::Path::new(path.as_ref()).file_name())
        .map(|name| oxyde_core::utils::path_text::display(&name.to_string_lossy()));
    let mut args = crate::i18n::FluentArgs::new();
    args.set("count", paths.len());
    args.set("number", format_number(paths.len() as u64, i18n.language()));
    args.set("name", name.unwrap_or_default());
    i18n.text_with_args(crate::i18n::Message::DuplicateLastCopy, &args)
}

pub fn error_detail(detail: &str, i18n: &crate::i18n::I18n) -> String {
    use crate::i18n::{FluentArgs, Message};
    use oxyde_core::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
    if let Some(missing) = oxyde_core::models::error::NotEnoughSpace::from_message(detail) {
        let mut text = i18n.text(Message::SystemErrorDiskFull).to_string();
        let lines = missing.amounts.map(|it| space_amounts(it, i18n));
        for line in lines.into_iter().flat_map(|it| {
            let needed = std::iter::once(it.needed).chain(it.promised);
            needed.chain([it.free, it.missing])
        }) {
            text.push('\n');
            text.push_str(&line);
        }
        return text;
    }
    if let Some(error) = crate::platform::AdministratorError::from_message(detail) {
        use crate::platform::AdministratorError;
        if let AdministratorError::Unnamed(path) = &error {
            let mut args = crate::i18n::FluentArgs::new();
            args.set("path", path.as_str());
            return i18n
                .text_with_args(Message::AdministratorUnnamed, &args)
                .to_string();
        }
        return i18n
            .text(match error {
                AdministratorError::Refused(_) => Message::AdministratorRefused,
                AdministratorError::Lost(_) => Message::AdministratorTransferLost,
                _ => Message::AdministratorUnavailable,
            })
            .to_string();
    }
    if let Some(refusal) = oxyde_core::models::error::LastCopyRefusal::from_message(detail) {
        use oxyde_core::models::error::LastCopyRefusal;
        return match refusal {
            LastCopyRefusal::LastCopies(paths) => no_copy_left(&paths, i18n).to_string(),
            LastCopyRefusal::NoAnswer => i18n.text(Message::DuplicateLastCopyUnknown).to_string(),
        };
    }
    if let Some(left) = oxyde_core::models::error::FilesNotGiven::from_message(detail) {
        let (heading, cause) = files_not_given(&left, i18n);
        return format!("{heading}\n{cause}");
    }
    if let Some((failure, _)) =
        oxyde_platform_api::commands::volume_format::FormatFailure::from_message(detail)
    {
        return format_failure(&failure, i18n);
    }
    if let Some(batch) = oxyde_core::models::error::DeleteBatchFailure::from_message(detail) {
        let mut text = items_not_deleted(&batch, i18n).to_string();
        text.push('\n');
        text.push_str(&error_detail(&batch.first, i18n));
        return text;
    }
    if let Some(count) = oxyde_core::models::error::TrashSelectionUnavailable::from_message(detail)
    {
        let mut args = FluentArgs::new();
        args.set("count", count);
        return i18n
            .text_with_args(Message::TrashSelectionUnavailable, &args)
            .to_string();
    }
    if let Some(recovery) = oxyde_core::models::error::ArchiveRecoveryFailure::from_message(detail)
    {
        let mut args = FluentArgs::new();
        args.set(
            "locations",
            recovery
                .locations
                .iter()
                .map(|path| display_paths(path))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let mut text = i18n
            .text_with_args(
                if recovery.completed {
                    Message::ArchiveRecoveryCompleted
                } else {
                    Message::ArchiveRecoveryStopped
                },
                &args,
            )
            .to_string();
        let cause = &recovery.cause;
        if recovery_cause_is_explained(cause) {
            text.push('\n');
            text.push_str(&error_detail(cause, i18n));
        }
        if recovery.omitted > 0 {
            args.set("count", format_number(recovery.omitted, i18n.language()));
            text.push('\n');
            text.push_str(&i18n.text_with_args(Message::ArchiveRecoveryMore, &args));
        }
        return text;
    }
    if oxyde_core::models::error::ArchiveProcessingFailure::from_message(detail) {
        return i18n.text(Message::ArchiveProcessingFailed).to_string();
    }
    if oxyde_core::models::error::ArchiveUnverified::from_message(detail) {
        return i18n.text(Message::ArchiveUnverifiedRefused).to_string();
    }
    if let Some(failure) = oxyde_core::models::error::ArchivePasswordFailure::from_message(detail) {
        return i18n
            .text(match failure {
                oxyde_core::models::error::ArchivePasswordFailure::Required => {
                    Message::ArchivePasswordRequired
                }
                oxyde_core::models::error::ArchivePasswordFailure::Wrong => {
                    Message::ArchivePasswordRejected
                }
            })
            .to_string();
    }
    if let Some(failure) = oxyde_core::models::error::ArchiveListingFailure::from_message(detail) {
        return match failure {
            oxyde_core::models::error::ArchiveListingFailure::MetadataLimit => {
                let mut args = FluentArgs::new();
                args.set(
                    "limit",
                    format_size(
                        oxyde_archive_protocol::utils::archive_listing_protocol::MAX_REPLY as u64,
                        false,
                        true,
                        i18n.language(),
                    ),
                );
                i18n.text_with_args(Message::ArchiveListingMetadataLimit, &args)
                    .to_string()
            }
            oxyde_core::models::error::ArchiveListingFailure::WorkerFailed => {
                i18n.text(Message::ArchiveListingWorkerFailed).to_string()
            }
        };
    }
    if oxyde_core::models::error::ExclusiveRenameUnavailable::from_message(detail) {
        return i18n.text(Message::BatchUnprotected).to_string();
    }
    if oxyde_core::models::error::DeleteAccessDenied::from_message(detail) {
        return i18n.text(Message::ShellDeleteAccessDenied).to_string();
    }
    if detail.contains(oxyde_core::models::error::CLIPBOARD_BUSY) {
        return i18n.text(Message::ClipboardBusy).to_string();
    }
    if detail.contains(oxyde_core::models::error::PASTE_UNREADABLE_FOR_PHONE) {
        return i18n.text(Message::PasteUnreadableForPhone).to_string();
    }
    if let Some((_, path)) = detail.split_once(oxyde_core::models::error::SHELL_NAME_UNADDRESSABLE)
    {
        let mut args = FluentArgs::new();
        args.set("path", display_paths(path.trim_start_matches(':').trim()));
        return i18n
            .text_with_args(Message::ShellNameUnaddressable, &args)
            .to_string();
    }
    if let Some(completed) = oxyde_core::models::error::ShellDeleteFailure::from_message(detail) {
        use oxyde_core::models::error::{ShellDeleteCause, ShellDeleteFailure};
        // A refusal Windows explains is actionable; only unexplained ones stay generic.
        match (completed, ShellDeleteFailure::cause(detail)) {
            (false, Some(ShellDeleteCause::InUse)) => {
                return i18n.text(Message::ShellDeleteInUse).to_string()
            }
            (false, Some(ShellDeleteCause::AccessDenied)) => {
                return i18n.text(Message::ShellDeleteAccessDenied).to_string()
            }
            (false, Some(ShellDeleteCause::NotRecyclable)) => {
                return i18n.text(Message::ShellDeleteNotRecyclable).to_string()
            }
            (true, Some(ShellDeleteCause::NotInBin)) => {
                return i18n.text(Message::ShellDeleteNotInBin).to_string()
            }
            (true, Some(ShellDeleteCause::NotRecyclable)) => {
                return i18n.text(Message::ShellDeleteDestroyed).to_string()
            }
            _ => {}
        }
        return i18n
            .text(if completed {
                Message::ShellDeleteCompletedError
            } else {
                Message::ShellDeleteUnconfirmed
            })
            .to_string();
    }
    if let Some(changed) = oxyde_core::models::error::HistoryDeleteFailure::from_message(detail) {
        return i18n
            .text(if changed {
                Message::HistoryDeleteChanged
            } else {
                Message::HistoryDeleteUnverified
            })
            .to_string();
    }
    if let Some(path) = oxyde_core::models::error::UnrepresentablePathFailure::from_message(detail)
    {
        let mut args = FluentArgs::new();
        args.set("path", path);
        return i18n
            .text_with_args(Message::UnrepresentablePath, &args)
            .to_string();
    }
    if let Some(path) = oxyde_core::models::error::MemberNameFailure::from_message(detail) {
        let mut args = FluentArgs::new();
        args.set("path", path);
        return i18n.text_with_args(Message::MemberName, &args).to_string();
    }
    if let Some(issue) = oxyde_core::models::error::TrashRestoreFailure::from_message(detail) {
        use oxyde_core::models::error::TrashRestoreIssue;
        let message = match issue {
            TrashRestoreIssue::Ambiguous => Message::TrashRestoreAmbiguous,
            TrashRestoreIssue::Changed => Message::TrashRestoreChanged,
            TrashRestoreIssue::Conflict => Message::TrashRestoreConflict,
            // An item that failed for its rights is told through `RestoreRightsLeft`.
            TrashRestoreIssue::Unavailable | TrashRestoreIssue::Rights => {
                Message::TrashRestoreUnavailable
            }
        };
        return i18n.text(message).to_string();
    }
    if let Some(path) = oxyde_core::models::error::MountNotEntered::from_message(detail) {
        let mut args = FluentArgs::new();
        args.set("path", display_paths(path));
        return i18n
            .text_with_args(Message::DeleteMountNotEntered, &args)
            .to_string();
    }
    if let Some(path) = oxyde_core::models::error::ArchiveLinkRefusal::from_message(detail) {
        let mut args = FluentArgs::new();
        args.set("path", display_paths(path));
        return i18n
            .text_with_args(Message::ArchiveLinkRefused, &args)
            .to_string();
    }
    if let Some(path) = oxyde_core::models::error::ArchiveHoldsLinks::from_message(detail) {
        let mut args = FluentArgs::new();
        args.set("path", display_paths(path));
        return i18n
            .text_with_args(Message::ArchiveHoldsLinks, &args)
            .to_string();
    }
    if let Some(issue) = oxyde_core::models::error::ArchiveLinkIssue::from_message(detail) {
        use oxyde_core::models::error::ArchiveLinkIssue;
        return i18n
            .text(match issue {
                ArchiveLinkIssue::Broken => Message::ArchiveLinkBroken,
                ArchiveLinkIssue::Folder => Message::ArchiveLinkFolder,
                ArchiveLinkIssue::Special => Message::ArchiveItemSpecial,
            })
            .to_string();
    }
    if let Some(path) = oxyde_core::models::error::SourceSelectionFailure::special_path(detail) {
        let mut args = FluentArgs::new();
        args.set("path", display_paths(path));
        return i18n
            .text_with_args(Message::TransferSourceSpecial, &args)
            .to_string();
    }
    if let Some(changed) = oxyde_core::models::error::SourceSelectionFailure::from_message(detail) {
        return i18n
            .text(if changed {
                Message::TransferSourceChanged
            } else {
                Message::TransferSourceUnverified
            })
            .to_string();
    }
    if detail.contains(oxyde_core::models::error::DESTINATION_INSIDE_SOURCE) {
        return i18n.text(Message::TransferInsideSource).to_string();
    }
    if detail.contains(oxyde_core::models::error::DESTINATION_CHANGED) {
        return i18n.text(Message::TransferDestinationChanged).to_string();
    }
    if detail.contains(oxyde_core::models::error::OVERLAPPING_SOURCES) {
        return i18n.text(Message::TransferOverlappingSources).to_string();
    }
    if detail.contains(oxyde_core::models::error::FILE_IDENTITY_UNAVAILABLE) {
        return i18n.text(Message::TransferIdentityUnavailable).to_string();
    }
    if detail.contains(oxyde_core::models::error::ITEM_LISTED_BUT_UNREACHABLE) {
        let mut args = FluentArgs::new();
        args.set("path", quoted_paths(detail).join(" → "));
        return i18n
            .text_with_args(Message::DeleteItemUnreachable, &args)
            .to_string();
    }
    if detail.contains(oxyde_core::models::error::MEMBER_DAMAGED) {
        return i18n.text(Message::TransferMemberDamaged).to_string();
    }
    if detail.contains(oxyde_core::models::error::LINKS_NOT_HELD) {
        return i18n.text(Message::TransferLinksNotHeld).to_string();
    }
    if detail.contains(oxyde_core::models::error::LINK_RIGHT_MISSING) {
        return i18n.text(Message::TransferLinkRightMissing).to_string();
    }
    if detail.contains(oxyde_core::models::error::COPY_TARGET_NOT_REPLACEABLE) {
        return i18n.text(Message::TransferTargetNotReplaceable).to_string();
    }
    if detail.contains(oxyde_core::models::error::COPY_DIFFERS_FROM_SOURCE) {
        let mut args = FluentArgs::new();
        args.set("path", quoted_paths(detail).join(" → "));
        return i18n
            .text_with_args(Message::TransferCopyDiffers, &args)
            .to_string();
    }
    if detail.contains(oxyde_core::models::error::MOVED_COPY_GONE) {
        return i18n.text(Message::TransferMovedCopyGone).to_string();
    }
    if detail.contains(oxyde_core::models::error::MOVED_SOURCE_CHANGED) {
        return i18n.text(Message::TransferMovedSourceChanged).to_string();
    }
    if detail.contains(oxyde_core::models::error::PORTABLE_DEVICE_GONE) {
        return i18n.text(Message::TransferPortableGone).to_string();
    }
    if detail.contains(oxyde_core::models::error::DEVICE_CONVERSION) {
        let mut args = FluentArgs::new();
        args.set(
            "path",
            quoted_paths(detail).into_iter().next().unwrap_or_default(),
        );
        return format!(
            "{}\n{}",
            i18n.text_with_args(Message::TransferDeviceConversion, &args),
            i18n.text(Message::DeviceConversionAdvice)
        );
    }
    if detail.contains(oxyde_core::models::error::PORTABLE_ARCHIVE_TRANSFER) {
        return i18n.text(Message::TransferPortableArchive).to_string();
    }
    if detail.contains(oxyde_core::models::error::PORTABLE_HOLDS_NO_LINK) {
        let mut args = FluentArgs::new();
        args.set("path", quoted_paths(detail).join(", "));
        return i18n
            .text_with_args(Message::TransferPortableLink, &args)
            .to_string();
    }
    if oxyde_core::models::error::ArchiveSourceConflict::from_message(detail) {
        return i18n.text(Message::ArchiveSourceChanged).to_string();
    }
    if detail.contains(oxyde_core::models::error::ARCHIVE_READ_ONLY) {
        return i18n.text(Message::ArchiveReadOnly).to_string();
    }
    let Some(failure) = ArchiveLimitFailure::from_message(detail) else {
        // Sent without a path nor a code when the operation concerns a single place.
        match detail {
            "error_access_denied" => {
                return i18n.text(Message::SystemErrorAccessDenied).to_string();
            }
            "error_disk_full" => return i18n.text(Message::SystemErrorDiskFull).to_string(),
            _ => {}
        }
        if let Some(message) = system_errors::message(detail) {
            let mut text = i18n.text(message).to_string();
            let paths = quoted_paths(detail);
            if !paths.is_empty() {
                // A transfer names its source then its destination: either may be the
                // one refused, so both are shown.
                let mut args = FluentArgs::new();
                args.set("path", paths.join(" → "));
                text.push('\n');
                text.push_str(&i18n.text_with_args(Message::SystemErrorItem, &args));
            }
            return text;
        }
        return display_paths(detail);
    };
    let message = match failure.kind {
        ArchiveLimitKind::Bytes => Message::ArchiveLimitBytes,
        ArchiveLimitKind::SourceBytes => Message::ArchiveLimitSourceBytes,
        ArchiveLimitKind::EncodedBytes => Message::ArchiveLimitEncodedBytes,
        ArchiveLimitKind::Entries => Message::ArchiveLimitEntries,
        ArchiveLimitKind::Depth => Message::ArchiveLimitDepth,
        ArchiveLimitKind::Seconds => Message::ArchiveLimitTime,
        ArchiveLimitKind::Decoded => Message::ArchiveLimitDecoded,
        ArchiveLimitKind::OpenFiles => Message::ArchiveLimitOpenFiles,
        ArchiveLimitKind::LinkTargets => Message::ArchiveLimitLinkTargets,
    };
    let limit = match failure.kind {
        ArchiveLimitKind::Bytes
        | ArchiveLimitKind::SourceBytes
        | ArchiveLimitKind::EncodedBytes
        | ArchiveLimitKind::Decoded
        | ArchiveLimitKind::LinkTargets => format_size(failure.limit, false, true, i18n.language()),
        ArchiveLimitKind::Seconds => format_number(failure.limit.div_ceil(60), i18n.language()),
        _ => format_number(failure.limit, i18n.language()),
    };
    let mut args = FluentArgs::new();
    args.set("limit", limit);
    i18n.text_with_args(message, &args).to_string()
}

/// The quoted paths of a raw message, in order, shown without their `\\?\` prefix.
fn quoted_paths(text: &str) -> Vec<String> {
    use std::sync::LazyLock;
    static QUOTED: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#""(?:\\.|[^"\\])*""#).unwrap());
    QUOTED
        .find_iter(text)
        .filter_map(|quoted| {
            let path = serde_json::from_str::<String>(quoted.as_str()).ok()?;
            let bytes = path.as_bytes();
            let is_path = path.starts_with(r"\\")
                || (bytes.len() >= 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && matches!(bytes[2], b'\\' | b'/'))
                || path.starts_with('/');
            is_path.then(|| display_paths(quoted.as_str()).trim_matches('"').to_string())
        })
        .collect()
}

/// Presentation only: retain extended/native paths in all filesystem operations.
pub fn display_paths(text: &str) -> String {
    use regex::{Captures, Regex};
    use std::sync::LazyLock;
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""(?:\\.|[^"\\])*""#).unwrap());
    static DRIVE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\\\\?\\([A-Za-z]:[\\/])").unwrap());
    static UNC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\\\\\?\\UNC\\").unwrap());
    let quoted = QUOTED.replace_all(text, |captures: &Captures| {
        let raw = &captures[0];
        match serde_json::from_str::<String>(raw) {
            Ok(path)
                if path.starts_with(r"\\")
                    || (path.len() >= 3
                        && path.as_bytes()[0].is_ascii_alphabetic()
                        && path.as_bytes()[1] == b':'
                        && matches!(path.as_bytes()[2], b'\\' | b'/')) =>
            {
                format!("\"{path}\"")
            }
            _ => raw.to_string(),
        }
    });
    let unc = UNC.replace_all(&quoted, r"\\");
    DRIVE.replace_all(&unc, "$1").into_owned()
}

#[cfg(test)]
mod displayed_path_tests {
    use super::display_paths;
    #[test]
    fn displays_native_dos_unc_and_debug_paths_without_changing_other_namespaces() {
        assert_eq!(
            display_paths(r"Changed: \\?\C:\École\file.txt"),
            r"Changed: C:\École\file.txt"
        );
        assert_eq!(
            display_paths(r"Export: \\?\UNC\server\share\file.txt"),
            r"Export: \\server\share\file.txt"
        );
        let raw = format!(
            "Cannot copy {:?}",
            std::path::Path::new(r"\\?\C:\École\new.txt")
        );
        assert_eq!(display_paths(&raw), "Cannot copy \"C:\\École\\new.txt\"");
        let device = r"\\?\Volume{123}\file.txt";
        assert_eq!(display_paths(device), device);
        assert_eq!(display_paths("ordinary text"), "ordinary text");
    }
}
