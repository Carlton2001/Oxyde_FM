//! Format-specific conversions at the codec boundary.
use crate::models::error::ArchivePasswordFailure;
use oxyde_archive_protocol::utils::archive_password::ArchiveSecret;

pub(crate) fn seven_password(secret: &ArchiveSecret) -> sevenz_rust2::Password {
    sevenz_rust2::Password::from(secret.expose())
}

/// A ZIP refusal caused by encryption, or `None` for any other error.
pub(crate) fn zip_failure(error: &zip::result::ZipError) -> Option<ArchivePasswordFailure> {
    use zip::result::ZipError;
    match error {
        ZipError::InvalidPassword => Some(ArchivePasswordFailure::Wrong),
        ZipError::UnsupportedArchive(detail) if *detail == ZipError::PASSWORD_REQUIRED => {
            Some(ArchivePasswordFailure::Required)
        }
        _ => None,
    }
}

/// A 7z refusal caused by encryption. Without a password, a bad-password guess means
/// the content needs one.
pub(crate) fn seven_failure(
    error: &sevenz_rust2::Error,
    tried: bool,
) -> Option<ArchivePasswordFailure> {
    match error {
        sevenz_rust2::Error::PasswordRequired => Some(ArchivePasswordFailure::Required),
        sevenz_rust2::Error::MaybeBadPassword(_) if tried => Some(ArchivePasswordFailure::Wrong),
        sevenz_rust2::Error::MaybeBadPassword(_) => Some(ArchivePasswordFailure::Required),
        _ => None,
    }
}
