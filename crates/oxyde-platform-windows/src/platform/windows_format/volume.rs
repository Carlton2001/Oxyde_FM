//! A volume as Windows names it: by its letter, or by its GUID when a disk reset has
//! just made it and no letter is known yet.
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct VolumeName(String);

impl VolumeName {
    pub(super) fn letter(letter: char) -> Self {
        Self(format!("{letter}:"))
    }

    /// From `\\?\Volume{…}\`, as `FindFirstVolumeW` lists it.
    pub(super) fn guid(path: &str) -> Option<Self> {
        let name = path.strip_prefix(r"\\?\")?.trim_end_matches('\\');
        (name.starts_with("Volume{") && name.ends_with('}')).then(|| Self(name.to_string()))
    }

    /// The device to open: `\\.\F:` or `\\.\Volume{…}`.
    pub(super) fn device(&self) -> String {
        format!(r"\\.\{}", self.0)
    }

    /// The name `QueryDosDeviceW` resolves: `F:` or `Volume{…}`.
    pub(super) fn dos(&self) -> &str {
        &self.0
    }

    /// The root `FormatEx` takes: `F:\`, or `\\?\Volume{…}` without the final
    /// backslash, which it does not complete on.
    pub(super) fn root(&self) -> String {
        if self.0.len() == 2 {
            format!(r"{}\", self.0)
        } else {
            format!(r"\\?\{}", self.0)
        }
    }
}

impl fmt::Display for VolumeName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
