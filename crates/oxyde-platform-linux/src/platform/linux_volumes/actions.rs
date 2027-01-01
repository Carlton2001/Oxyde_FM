//! Unlocking, mounting, unmounting and ejection through UDisks2. The calls let polkit ask for
//! authentication, as GNOME does; they block until the user answers.
use super::layers;
use super::secrets;
use super::udisks::{self, Block, ENCRYPTED};
use crate::platform::{PasswordForm, PasswordSave, VeraCryptOptions, VolumeError};
use std::time::{Duration, Instant};

const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
/// UDisks2 probes an unlocked volume in the background: its filesystem appears meanwhile.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const PROBE_INTERVAL: Duration = Duration::from_millis(100);

/// The filesystems to unmount, the volumes to lock, then the drive call that releases the
/// device.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Release {
    pub unmount: Vec<String>,
    pub lock: Vec<String>,
    pub drive: Option<(String, &'static str)>,
}

/// Mounts a block listed by `inventory::unmounted` where UDisks2 chooses, under
/// `/run/media/$USER`. A locked one opens with the password kept in the keyring, if any.
pub(super) fn mount(id: &str) -> Result<String, VolumeError> {
    check_block(id)?;
    let blocks = udisks::blocks().map_err(volume_error)?;
    match blocks.iter().find(|block| block.object == id) {
        Some(block) if layers::is_locked(block, &blocks) => unlock_with_kept(block, &blocks),
        Some(block) => mount_filesystem(block),
        None => mount_block(id),
    }
}

/// Mounts a filesystem, unless it is: the desktop may have mounted it first.
fn mount_filesystem(block: &Block) -> Result<String, VolumeError> {
    mounted_point(block).map_or_else(|| mount_block(&block.object), Ok)
}

fn mounted_point(block: &Block) -> Option<String> {
    block.mount_points.as_ref()?.first().cloned()
}

fn mount_block(id: &str) -> Result<String, VolumeError> {
    let error = match udisks::mount(id) {
        Err(error) => error,
        Ok(point) => return Ok(point),
    };
    // Mounted since it was listed.
    if matches!(&error, zbus::Error::MethodError(name, ..) if name.as_str() == ALREADY_MOUNTED) {
        let blocks = udisks::blocks().map_err(volume_error)?;
        let point = blocks.iter().find(|block| block.object == id);
        if let Some(point) = point.and_then(mounted_point) {
            return Ok(point);
        }
    }
    Err(mount_error(error))
}

fn unlock_with_kept(block: &Block, blocks: &[Block]) -> Result<String, VolumeError> {
    // Without a UUID, as VeraCrypt volumes, nothing would tell whose password it is.
    let kept = (!block.uuid.is_empty()).then(|| secrets::lookup(&block.uuid));
    let form = PasswordForm {
        saving: matches!(kept, Some(Ok(_))),
        // UDisks2 only tells them from random data once unlocked.
        veracrypt: matches!(block.id_type.as_str(), "crypto_TCRYPT" | "crypto_unknown"),
    };
    let password = match kept {
        Some(Ok(Some(password))) => password,
        Some(Err(error)) => {
            log::info!("No keyring for the password of {}: {error}", block.object);
            return Err(VolumeError::PasswordRequired(form));
        }
        _ => return Err(VolumeError::PasswordRequired(form)),
    };
    match open(block, &password, Default::default(), blocks) {
        // Changed since: the one the user types replaces it.
        Err(VolumeError::WrongPassword) => Err(VolumeError::PasswordRequired(form)),
        result => result,
    }
}

/// Keeps the password of an encrypted block in the keyring, or forgets it.
pub(super) fn save_password(
    id: &str,
    password: &str,
    save: PasswordSave,
    label: &str,
) -> Result<(), VolumeError> {
    let blocks = udisks::blocks().map_err(volume_error)?;
    let uuid = blocks
        .iter()
        .find(|block| block.object == id)
        .map(|block| block.uuid.as_str())
        .filter(|uuid| !uuid.is_empty())
        .ok_or_else(|| VolumeError::Other(format!("{id} has no UUID")))?;
    secrets::save(uuid, password, save, label).map_err(|error| {
        if secrets::keeps_for_good_only(&error) {
            VolumeError::NoSessionKeyring
        } else {
            VolumeError::Other(error.to_string())
        }
    })
}

fn check_block(id: &str) -> Result<(), VolumeError> {
    if id.starts_with("/org/freedesktop/UDisks2/block_devices/") {
        return Ok(());
    }
    Err(VolumeError::Other(format!(
        "{id} is not a UDisks2 block device"
    )))
}

fn mount_error(error: zbus::Error) -> VolumeError {
    match volume_error(error) {
        VolumeError::Other(detail) if hibernated(&detail) => VolumeError::WindowsHibernated,
        error => error,
    }
}

/// Unlocks an encrypted block listed by `inventory::unmounted` and mounts what it holds: its
/// filesystem, or the largest of its LVM volumes, the others being listed beside it. One that
/// gives nothing to mount is locked again.
pub(super) fn unlock(
    id: &str,
    password: &str,
    options: VeraCryptOptions,
) -> Result<String, VolumeError> {
    check_block(id)?;
    let blocks = udisks::blocks().map_err(volume_error)?;
    let block = blocks
        .iter()
        .find(|block| block.object == id)
        .ok_or_else(|| VolumeError::Other(format!("{id} is gone")))?;
    open(block, password, options, &blocks)
}

/// `before` is what the system listed while `block` was locked.
fn open(
    block: &Block,
    password: &str,
    options: VeraCryptOptions,
    before: &[Block],
) -> Result<String, VolumeError> {
    let bitlocker = block.id_type == "BitLocker";
    let volume = udisks::unlock(&block.object, password, options).map_err(|error| {
        match volume_error(error) {
            VolumeError::Other(detail) if refused_password(&detail, bitlocker) => {
                VolumeError::WrongPassword
            }
            error => error,
        }
    })?;
    let mounted = mount_unlocked(&volume, before);
    if mounted.is_err() {
        // One whose LVM volumes the system started is in use, and stays unlocked for them.
        lock(&block.object);
    }
    mounted
}

fn mount_unlocked(volume: &str, before: &[Block]) -> Result<String, VolumeError> {
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        let blocks = udisks::blocks().map_err(volume_error)?;
        match content(volume, before, &blocks) {
            Content::Filesystem(block) => return mount_filesystem(block),
            Content::Awaited if Instant::now() < deadline => std::thread::sleep(PROBE_INTERVAL),
            Content::Awaited | Content::Nothing => return Err(VolumeError::NoFileSystem),
        }
    }
}

/// What an unlocked volume gives to mount.
enum Content<'a> {
    Filesystem(&'a Block),
    /// UDisks2 has not read it yet, or the system has not started its LVM volumes.
    Awaited,
    Nothing,
}

/// `before` is what the system listed while `volume` was locked.
fn content<'a>(volume: &str, before: &[Block], blocks: &'a [Block]) -> Content<'a> {
    let Some(unlocked) = blocks.iter().find(|block| block.object == volume) else {
        return Content::Awaited;
    };
    if unlocked.mount_points.is_some() {
        return Content::Filesystem(unlocked);
    }
    if unlocked.id_type == "LVM2_member" {
        return blocks
            .iter()
            .filter(|block| !before.iter().any(|known| known.object == block.object))
            .filter(|block| block.drive.is_none() && block.loop_backing.is_none())
            .filter(|block| block.mount_points.is_some() && !block.hint_ignore)
            .max_by_key(|block| block.size)
            .map_or(Content::Awaited, Content::Filesystem);
    }
    if unlocked.id_usage.is_empty() && !unlocked.partitioned {
        return Content::Awaited;
    }
    Content::Nothing
}

/// cryptsetup's words, through libblockdev; the older one gives the text of `EPERM`. For
/// BitLocker, a wrong password ends as an invalid argument.
fn refused_password(detail: &str, bitlocker: bool) -> bool {
    let detail = detail.to_lowercase();
    ["incorrect passphrase", "operation not permitted"]
        .iter()
        .any(|clue| detail.contains(clue))
        || bitlocker && detail.contains("failed to activate device: invalid argument")
}

/// Locks an encrypted block whose volume is unmounted. A failure leaves it unlocked, which
/// the drive list shows.
fn lock(encrypted: &str) {
    if let Err(error) = udisks::call(encrypted, ENCRYPTED, "Lock") {
        log::warn!("{encrypted} stays unlocked: {error}");
    }
}

/// ntfs-3g refuses a volume that Windows hibernated, including after a Fast Startup shutdown.
fn hibernated(detail: &str) -> bool {
    let detail = detail.to_lowercase();
    ["hibernat", "fast restart", "fast startup"]
        .iter()
        .any(|clue| detail.contains(clue))
}

/// As Nautilus, an encrypted volume is locked too, and asks for its password again.
pub(super) fn unmount(path: &str) -> Result<(), VolumeError> {
    let blocks = udisks::blocks().map_err(volume_error)?;
    let block = mounted_at(&blocks, path)?;
    udisks::call(&block.object, FILESYSTEM, "Unmount")
        .map_err(|error| named(volume_error(error), block))?;
    if let Some(encrypted) = &block.unlocked_from {
        lock(encrypted);
    }
    Ok(())
}

pub(super) fn eject(path: &str) -> Result<(), VolumeError> {
    let blocks = udisks::blocks().map_err(volume_error)?;
    let release = release(&blocks, path)?;
    for object in &release.unmount {
        match udisks::call(object, FILESYSTEM, "Unmount") {
            // A partition unmounted meanwhile is already released.
            Err(zbus::Error::MethodError(name, ..)) if name.as_str() == NOT_MOUNTED => {}
            result => result.map_err(|error| {
                let error = volume_error(error);
                match blocks.iter().find(|block| &block.object == object) {
                    Some(block) => named(error, block),
                    None => error,
                }
            })?,
        }
    }
    release.lock.iter().for_each(|encrypted| lock(encrypted));
    match release.drive {
        Some((object, method)) => udisks::call(&object, DRIVE, method).map_err(volume_error),
        None => Ok(()),
    }
}

/// Every mounted partition of the drive, and every unlocked one, so that powering it off cuts
/// no filesystem. Optical media are ejected; other drives are powered off as Windows' safe removal.
pub(super) fn release(blocks: &[Block], path: &str) -> Result<Release, VolumeError> {
    let block = mounted_at(blocks, path)?;
    let Some(drive) = &block.drive else {
        return Ok(Release {
            unmount: vec![block.object.clone()],
            lock: block.unlocked_from.iter().cloned().collect(),
            drive: None,
        });
    };
    let on_drive = |other: &&Block| {
        other
            .drive
            .as_ref()
            .is_some_and(|other| other.object == drive.object)
    };
    let lock = blocks
        .iter()
        .filter(on_drive)
        .filter(|other| other.encrypted && !layers::is_locked(other, blocks))
        .map(|other| other.object.clone())
        .collect();
    let unmount = blocks
        .iter()
        .filter(on_drive)
        .filter(|other| {
            other
                .mount_points
                .as_ref()
                .is_some_and(|points| !points.is_empty())
        })
        .map(|other| other.object.clone())
        .collect();
    let method = if drive.optical && drive.ejectable {
        Some("Eject")
    } else if drive.can_power_off {
        Some("PowerOff")
    } else if drive.ejectable {
        Some("Eject")
    } else {
        None
    };
    Ok(Release {
        unmount,
        lock,
        drive: method.map(|method| (drive.object.clone(), method)),
    })
}

/// Names the processes that keep a busy filesystem open.
fn named(error: VolumeError, block: &Block) -> VolumeError {
    match error {
        VolumeError::Busy(_) => VolumeError::Busy(super::holders::holders(
            block.mount_points.as_deref().unwrap_or_default(),
        )),
        error => error,
    }
}

fn mounted_at<'a>(blocks: &'a [Block], path: &str) -> Result<&'a Block, VolumeError> {
    blocks
        .iter()
        .find(|block| {
            block
                .mount_points
                .as_ref()
                .is_some_and(|points| points.iter().any(|point| point == path))
        })
        .ok_or_else(|| VolumeError::Other(format!("{path} is not a UDisks2 volume")))
}

const NOT_MOUNTED: &str = "org.freedesktop.UDisks2.Error.NotMounted";
const ALREADY_MOUNTED: &str = "org.freedesktop.UDisks2.Error.AlreadyMounted";

pub(super) fn volume_error(error: zbus::Error) -> VolumeError {
    let zbus::Error::MethodError(name, detail, _) = &error else {
        return VolumeError::Other(error.to_string());
    };
    match name.as_str().strip_prefix("org.freedesktop.UDisks2.Error.") {
        Some("NotAuthorizedDismissed" | "Cancelled") => VolumeError::Cancelled,
        Some("NotAuthorized" | "NotAuthorizedCanObtain") => VolumeError::NotAuthorized,
        Some("DeviceBusy") => VolumeError::Busy(Vec::new()),
        _ => VolumeError::Other(detail.clone().unwrap_or_else(|| name.to_string())),
    }
}

#[cfg(test)]
#[path = "tests/actions.rs"]
mod tests;
