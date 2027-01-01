//! Release updates, in the Tauri updater format shared with Oxyde 1.x.
//! The manifest and the signatures come from the release workflow. Each installation
//! reads its own manifest entry: Tauri clients ignore the Linux ones.
use base64::Engine;
use oxyde_platform_api::platform::{Installation, ReleaseSignature};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const MANIFEST_URL: &str =
    "https://github.com/Carlton2001/Oxyde_FM/releases/latest/download/latest.json";
const DOWNLOAD_PREFIX: &str = "https://github.com/Carlton2001/Oxyde_FM/releases/download/";
const RELEASE_PAGE_PREFIX: &str = "https://github.com/Carlton2001/Oxyde_FM/releases/tag/v";
/// Minisign public key of the updater, as published in the Tauri configuration.
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDc0RjI1QzVCNzlERkZGNzcKUldSMy85OTVXMXp5ZEJMSEIzV254Z0FhTjFBeENLVUpXbHpEVlBYdzRNY3Q0MlZmeGliYnJvQmIK";
const MANIFEST_LIMIT: usize = 64 * 1024;
const SETUP_LIMIT: usize = 512 * 1024 * 1024;
/// Starts the name of the folder made for each download.
const FOLDER_PREFIX: &str = "oxyde-update-";
/// Long enough for any Setup still running to have ended.
const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    url: String,
    signature: String,
    /// What a user downloads by hand: the package when published, else the release page.
    manual: String,
}

impl Update {
    pub fn manual_download(&self) -> &str {
        &self.manual
    }
}

#[derive(serde::Deserialize)]
struct Manifest {
    version: String,
    platforms: HashMap<String, Asset>,
}

#[derive(serde::Deserialize)]
struct Asset {
    url: String,
    signature: String,
}

/// Fetch the latest manifest; `None` when this build is current or receives no releases.
pub fn check() -> Result<Option<Update>, String> {
    let installation = crate::native::platform().installation();
    if installation == Installation::Unmanaged {
        return Ok(None);
    }
    let bytes = crate::native::platform()
        .download(MANIFEST_URL, MANIFEST_LIMIT)
        .map_err(|error| error.to_string())?;
    parse_manifest(&bytes, env!("CARGO_PKG_VERSION"), installation)
}

/// Download the release file and keep it only if its signature matches the key of its
/// system: the Tauri updater key on Windows, Oxyde's package signing key on Linux.
pub fn download(update: &Update) -> Result<PathBuf, String> {
    let platform = crate::native::platform();
    let Installation::SelfUpdating { signature, .. } = platform.installation() else {
        return Err("This copy of Oxyde does not install updates".into());
    };
    let name = update
        .url
        .rsplit('/')
        .next()
        .filter(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|part| part.is_ascii_alphanumeric() || matches!(part, '.' | '_' | '-'))
        })
        .ok_or_else(|| format!("Unexpected update file {}", update.url))?;
    let bytes = platform
        .download(&update.url, SETUP_LIMIT)
        .map_err(|error| error.to_string())?;
    if signature == ReleaseSignature::Minisign {
        verify(&bytes, &update.signature, PUBLIC_KEY)?;
    }
    // The directory outlives Oxyde on Windows: Setup runs after the application exits.
    let directory = tempfile::Builder::new()
        .prefix(FOLDER_PREFIX)
        .tempdir()
        .map_err(|error| error.to_string())?
        .keep();
    let path = directory.join(name);
    let written = std::fs::write(&path, bytes)
        .map_err(|error| error.to_string())
        .and_then(|()| match signature {
            ReleaseSignature::Minisign => Ok(()),
            // gpgv reads files: the archive is checked where it was written, before any use.
            ReleaseSignature::OpenPgp => platform
                .verify_openpgp(&path, update.signature.as_bytes())
                .map_err(|error| error.to_string()),
        });
    if let Err(error) = written {
        let _ = std::fs::remove_dir_all(&directory);
        return Err(error);
    }
    Ok(path)
}

/// Install the downloaded release; Oxyde starts again once this process has exited.
/// A release that cannot be started is removed with its folder.
pub fn launch(setup: &std::path::Path) -> Result<(), String> {
    crate::native::platform()
        .launch_update(setup)
        .map_err(|error| {
            discard(setup);
            error.to_string()
        })
}

/// Remove a downloaded release that will not be installed, with the folder `download` made for it.
pub fn discard(setup: &std::path::Path) {
    let Some(directory) = setup.parent() else {
        return;
    };
    let ours = directory
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(FOLDER_PREFIX));
    if ours {
        if let Err(error) = std::fs::remove_dir_all(directory) {
            log::warn!(
                "Cannot remove the downloaded update {}: {error}",
                directory.display()
            );
        }
    }
}

/// Removes from `temporary` the releases downloaded more than a day before `now`: on Windows,
/// Setup cannot remove its own file. A folder that holds anything else is left. Blocking.
pub fn remove_old_downloads(temporary: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(temporary) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(FOLDER_PREFIX) {
            continue;
        }
        let folder = entry.path();
        let Some(release) = old_download(&folder, now) else {
            continue;
        };
        // Neither call removes anything but these two: what came meanwhile keeps its folder.
        let removed = std::fs::remove_file(release).and_then(|()| std::fs::remove_dir(&folder));
        match removed {
            Ok(()) => log::info!("Old update removed: {}", folder.display()),
            Err(error) => log::debug!("Old update left in {}: {error}", folder.display()),
        }
    }
}

/// The release that is all `folder` holds, both untouched for a day.
fn old_download(folder: &Path, now: SystemTime) -> Option<PathBuf> {
    let old = |metadata: &std::fs::Metadata| {
        let age = now.duration_since(metadata.modified().ok()?).ok()?;
        (age > KEPT_FOR).then_some(())
    };
    // A link to a folder is none.
    let metadata = std::fs::symlink_metadata(folder).ok()?;
    if !metadata.is_dir() {
        return None;
    }
    old(&metadata)?;
    let mut entries = std::fs::read_dir(folder).ok()?;
    let release = entries.next()?.ok()?;
    if entries.next().is_some() || !is_release_name(release.file_name().to_str()?) {
        return None;
    }
    let metadata = std::fs::symlink_metadata(release.path()).ok()?;
    if !metadata.is_file() {
        return None;
    }
    old(&metadata)?;
    Some(release.path())
}

/// The name of a file the release workflow publishes for an installation that updates itself.
fn is_release_name(name: &str) -> bool {
    [
        ("Oxyde_FM_", "_x64-setup.exe"),
        ("oxyde-", "-x86_64-linux.tar.gz"),
    ]
    .iter()
    .filter_map(|(start, end)| name.strip_prefix(start)?.strip_suffix(end))
    .any(|version| is_newer(version, "0.0.0").is_ok())
}

fn parse_manifest(
    bytes: &[u8],
    current: &str,
    installation: Installation,
) -> Result<Option<Update>, String> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let version = manifest.version.trim_start_matches('v').to_owned();
    if !is_newer(&version, current)? {
        return Ok(None);
    }
    let key = match installation {
        Installation::Unmanaged => return Ok(None),
        Installation::SelfUpdating { manifest_key, .. } => Some(manifest_key),
        Installation::Package { manifest_key } => manifest_key,
    };
    let asset = key.and_then(|key| manifest.platforms.get(key));
    if let Some(asset) = asset {
        if !asset.url.starts_with(DOWNLOAD_PREFIX) {
            return Err(format!("Unexpected update location {}", asset.url));
        }
    }
    let page = format!("{RELEASE_PAGE_PREFIX}{version}");
    match (installation, asset) {
        // A release without a build for this system is not an update for it.
        (Installation::SelfUpdating { .. }, None) => Ok(None),
        (Installation::SelfUpdating { .. }, Some(asset)) => Ok(Some(Update {
            version,
            url: asset.url.clone(),
            signature: asset.signature.clone(),
            manual: page,
        })),
        (_, asset) => {
            let manual = asset.map_or(page, |asset| asset.url.clone());
            Ok(Some(Update {
                version,
                url: manual.clone(),
                signature: String::new(),
                manual,
            }))
        }
    }
}

fn is_newer(candidate: &str, current: &str) -> Result<bool, String> {
    let parse = |version: &str| -> Result<Vec<u64>, String> {
        let parts = version
            .split('.')
            .map(str::parse)
            .collect::<Result<Vec<u64>, _>>()
            .map_err(|_| format!("Invalid version {version}"))?;
        if parts.len() == 3 {
            Ok(parts)
        } else {
            Err(format!("Invalid version {version}"))
        }
    };
    Ok(parse(candidate)? > parse(current)?)
}

/// Tauri stores both the key and the signature as base64-wrapped minisign text.
fn verify(bytes: &[u8], signature: &str, public_key: &str) -> Result<(), String> {
    let text = |encoded: &str| -> Result<String, String> {
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded.trim())
            .map_err(|error| error.to_string())?;
        String::from_utf8(decoded).map_err(|error| error.to_string())
    };
    let key = minisign_verify::PublicKey::decode(&text(public_key)?)
        .map_err(|error| error.to_string())?;
    let signature =
        minisign_verify::Signature::decode(&text(signature)?).map_err(|error| error.to_string())?;
    key.verify(bytes, &signature, false)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "updates/tests/manifest.rs"]
mod tests;

#[cfg(test)]
#[path = "updates/tests/old_downloads.rs"]
mod old_download_tests;
