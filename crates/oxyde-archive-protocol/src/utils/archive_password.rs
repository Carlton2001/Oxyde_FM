//! Bounded transport value and listing worker password frames.
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use zeroize::Zeroizing;

/// Longest accepted password, in UTF-8 bytes.
pub const MAX_BYTES: usize = 1024;

/// A password whose `Debug` hides its value; its memory is cleared on drop.
#[derive(Clone, PartialEq, Eq)]
pub struct ArchiveSecret(Zeroizing<String>);

impl Serialize for ArchiveSecret {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.expose())
    }
}

impl<'de> Deserialize<'de> for ArchiveSecret {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // A refused value is still wiped when it drops here.
        let value = Zeroizing::new(String::deserialize(deserializer)?);
        if value.is_empty() || value.len() > MAX_BYTES {
            return Err(serde::de::Error::custom("invalid archive password"));
        }
        Ok(Self(value))
    }
}

impl ArchiveSecret {
    /// The bound is measured in UTF-8 bytes.
    ///
    /// ```
    /// use oxyde_archive_protocol::utils::archive_password::ArchiveSecret;
    /// assert!(ArchiveSecret::new("é".repeat(512)).is_some());
    /// assert!(ArchiveSecret::new("é".repeat(513)).is_none());
    /// ```
    pub fn new(value: String) -> Option<Self> {
        (!value.is_empty() && value.len() <= MAX_BYTES).then(|| Self(Zeroizing::new(value)))
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn validate(&self) -> io::Result<()> {
        if self.0.is_empty() || self.0.len() > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid archive password",
            ));
        }
        Ok(())
    }
}

impl std::fmt::Debug for ArchiveSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ArchiveSecret(..)")
    }
}

/// Parent side: sent once after the start gate, empty without a password.
pub fn send(output: &mut impl Write, secret: Option<&ArchiveSecret>) -> io::Result<()> {
    let bytes = secret.map_or(&b""[..], |secret| secret.expose().as_bytes());
    let mut frame = Zeroizing::new(Vec::with_capacity(2 + bytes.len()));
    frame.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    frame.extend_from_slice(bytes);
    output.write_all(&frame)?;
    output.flush()
}

/// Read exactly one bounded password after the worker start gate.
pub fn receive(input: &mut impl Read) -> io::Result<Option<ArchiveSecret>> {
    let mut length = [0; 2];
    input.read_exact(&mut length)?;
    let length = u16::from_le_bytes(length) as usize;
    if length > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Archive password too long",
        ));
    }
    let mut bytes = Zeroizing::new(vec![0; length]);
    input.read_exact(&mut bytes)?;
    if length == 0 {
        return Ok(None);
    }
    std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| ArchiveSecret::new(text.to_owned()))
        .map(Some)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid archive password"))
}

#[cfg(test)]
#[path = "archive_password/tests/compatibility.rs"]
mod compatibility;

#[cfg(test)]
#[path = "archive_password/tests/password_tests.rs"]
mod tests;
