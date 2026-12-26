//! How a copy secures its data, shown with its progress: a second fill for the bytes
//! read back behind those written, and past the last byte, the stage it is in.
use crate::i18n::{FluentArgs, I18n, Message};
use crate::theme::OxydeTheme;
use gpui::{Hsla, SharedString};
use oxyde_fs::systems::file_ops::{CopyStage, Verification};

/// The verified fill over the written one, for an operation that verifies by bytes.
/// Paused, both dim and keep apart by their lightness.
pub(super) fn verified_fill(
    verification: &Verification,
    paused: bool,
    theme: OxydeTheme,
) -> Option<(f32, Hsla)> {
    let fraction = verification.fraction()? as f32;
    Some((
        fraction,
        if paused {
            theme.success_text.opacity(0.5)
        } else {
            theme.success_text
        },
    ))
}

fn percent(verification: &Verification) -> Option<u32> {
    verification
        .fraction()
        .map(|fraction| (fraction * 100.0).floor() as u32)
}

/// The work past the last byte, short enough for a notification or a list row.
pub(super) fn short_stage(verification: &Verification, i18n: &I18n) -> SharedString {
    let verifying = |percent: u32| {
        let mut args = FluentArgs::new();
        args.set("percent", percent);
        i18n.text_with_args(Message::OpsStageVerifyingShort, &args)
    };
    match (verification.stage, percent(verification)) {
        (Some(CopyStage::Writing), _) => i18n.text(Message::OpsStageWritingShort),
        (Some(CopyStage::Verifying | CopyStage::VerifyingSource), Some(percent)) => {
            verifying(percent)
        }
        (Some(CopyStage::RemovingSource), _) => i18n.text(Message::OpsStageRemovingShort),
        // A copy still reading back on a helper thread.
        (_, Some(percent)) if percent < 100 => verifying(percent),
        _ => i18n.text(Message::OpsFinalizing),
    }
}

/// The work past the last byte, in full, for the operation's detail.
pub(super) fn stage(verification: &Verification, i18n: &I18n) -> SharedString {
    i18n.text(match verification.stage {
        Some(CopyStage::Writing) => Message::OpsStageWriting,
        Some(CopyStage::Verifying) => Message::OpsStageVerifying,
        Some(CopyStage::VerifyingSource) => Message::OpsStageVerifyingSource,
        Some(CopyStage::RemovingSource) => Message::OpsStageRemovingSource,
        None if percent(verification).is_some_and(|percent| percent < 100) => {
            Message::OpsStageVerifying
        }
        None => Message::OpsFinalizing,
    })
}

/// How much of the data is read back, or that all of it was once completed. Only a copy
/// compared with its source is said to be verified.
pub(super) fn verified_text(
    verification: &Verification,
    completed: bool,
    i18n: &I18n,
) -> Option<SharedString> {
    let percent = percent(verification)?;
    let (under_way, done) = match verification.compared {
        true => (Message::OpsVerified, Message::OpsAllVerified),
        false => (Message::OpsReadBack, Message::OpsAllReadBack),
    };
    if completed {
        return Some(i18n.text(done));
    }
    let mut args = FluentArgs::new();
    args.set("percent", percent);
    Some(i18n.text_with_args(under_way, &args))
}
