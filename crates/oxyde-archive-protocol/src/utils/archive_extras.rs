//! What an archive tells of a member that Oxyde does not use, given back as it was when the
//! archive is rebuilt.
use super::archive_io_protocol::{invalid, Format};
use serde::{Deserialize, Serialize};
use std::io;

/// A longer comment, or more records, are not kept.
const MAX_COMMENT: usize = 16 * 1024;
const MAX_RECORDS: usize = 16 * 1024;
/// Those of all the members of an archive.
pub const MAX_EXTRAS: usize = 64 * 1024 * 1024;
/// Of a ZIP, as its format has it.
pub const MAX_ARCHIVE_COMMENT: usize = u16::MAX as usize;
/// The names of a TAR header.
const MAX_OWNER: usize = 32;

/// What tells a link, and the mark of a Unix mode: they say what the member is.
const NOT_ATTRIBUTES: u16 = 0x8400;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Extras {
    /// Those of Windows, in a ZIP or a 7z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<u16>,
    /// In a ZIP.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// In a TAR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    /// The PAX records of a TAR, in their order, besides those that tell what the member is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<Record>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    pub user: u64,
    pub group: u64,
    pub user_name: String,
    pub group_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub key: String,
    #[serde(with = "hexadecimal")]
    pub value: Vec<u8>,
}

/// Short in JSON, whatever the bytes.
pub(super) mod hexadecimal {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], output: S) -> Result<S::Ok, S::Error> {
        let mut text = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            for digit in [byte >> 4, byte & 15] {
                text.push(char::from(b"0123456789abcdef"[usize::from(digit)]));
            }
        }
        output.serialize_str(&text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(input)?;
        let digit = |byte: u8| char::from(byte).to_digit(16).map(|digit| digit as u8);
        let pair = |pair: &[u8]| match pair {
            [high, low] => Some(digit(*high)? << 4 | digit(*low)?),
            _ => None,
        };
        let bytes = text.as_bytes().chunks(2).map(pair);
        let bytes: Option<Vec<u8>> = bytes.collect();
        bytes.ok_or_else(|| D::Error::custom("Invalid bytes"))
    }
}

/// Whether Oxyde gives back the record `key` as it found it: the others tell what the member
/// is, which may change.
fn kept(key: &str, value: &[u8]) -> bool {
    !matches!(key, "path" | "linkpath" | "size" | "hdrcharset" | "charset")
        && !key.starts_with("GNU.sparse.")
        && !key.is_empty()
        && !key.contains(|it: char| it == '=' || it.is_control())
        // The codec reads the records by lines.
        && !value.contains(&b'\n')
}

fn number(field: &[u8]) -> Option<u64> {
    if field[0] & 0x80 != 0 {
        let (first, others) = field.split_first()?;
        let mut others = others.iter();
        return (*first == 0x80).then_some(()).and_then(|()| {
            others.try_fold(0u64, |value, byte| {
                value.checked_mul(256)?.checked_add(u64::from(*byte))
            })
        });
    }
    let text = std::str::from_utf8(field).ok()?.trim_matches([' ', '\0']);
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

fn name(field: &[u8]) -> Option<String> {
    let end = field.iter().position(|byte| *byte == 0);
    let text = std::str::from_utf8(&field[..end.unwrap_or(field.len())]);
    text.ok().map(str::to_owned)
}

impl Extras {
    /// Those of a TAR member, from its header and its PAX records.
    pub fn of_tar<'a>(
        header: &[u8; 512],
        records: impl IntoIterator<Item = (&'a [u8], &'a [u8])>,
    ) -> Self {
        let owner = || {
            let named = &header[257..262] == b"ustar";
            let name = |field| {
                if named {
                    name(field)
                } else {
                    Some(String::new())
                }
            };
            Some(Owner {
                user: number(&header[108..116])?,
                group: number(&header[116..124])?,
                user_name: name(&header[265..297])?,
                group_name: name(&header[297..329])?,
            })
        };
        let kept = records.into_iter().filter_map(|(key, value)| {
            let key = std::str::from_utf8(key).ok()?;
            let value = value.to_vec();
            kept(key, &value).then(|| Record {
                key: key.into(),
                value,
            })
        });
        let mut extras = Self {
            owner: owner().filter(|owner| *owner != Owner::default()),
            records: kept.collect(),
            ..Self::default()
        };
        if extras.records_size() > MAX_RECORDS {
            extras.records.clear();
        }
        extras
    }

    /// Those of a member of a ZIP or a 7z. `usual`: what it has without any.
    pub fn of_windows(attributes: u32, usual: u16, comment: &str) -> Self {
        let attributes = attributes as u16 & !NOT_ATTRIBUTES;
        Self {
            attributes: (attributes != 0 && attributes != usual).then_some(attributes),
            comment: if comment.len() <= MAX_COMMENT {
                comment.into()
            } else {
                String::new()
            },
            ..Self::default()
        }
    }

    /// None when they say nothing, or when those of the archive take more than `left`.
    pub fn told(self, left: &mut usize) -> Option<Box<Self>> {
        if self == Self::default() {
            return None;
        }
        *left = left.checked_sub(self.size())?;
        Some(Box::new(self))
    }

    /// What an archive of this format says of them.
    pub fn stored_in(&self, format: Format) -> Option<Box<Self>> {
        let mut stored = self.clone();
        if format.is_tar() {
            (stored.attributes, stored.comment) = (None, String::new());
        } else {
            (stored.owner, stored.records) = (None, Vec::new());
            if format != Format::Zip {
                stored.comment.clear();
            }
        }
        (stored != Self::default()).then(|| Box::new(stored))
    }

    fn records_size(&self) -> usize {
        let size = |it: &Record| size_of::<Record>() + it.key.len() + it.value.len();
        self.records.iter().map(size).sum()
    }

    /// What they take in memory, besides what every member takes.
    pub fn size(&self) -> usize {
        self.comment.len() + self.records_size()
    }

    pub(super) fn validate(&self) -> io::Result<()> {
        let owners = |owner: &Owner| {
            [&owner.user_name, &owner.group_name]
                .iter()
                .all(|name| name.len() <= MAX_OWNER && !name.contains('\0'))
        };
        let valid = self.comment.len() <= MAX_COMMENT
            && self.attributes.is_none_or(|it| it & NOT_ATTRIBUTES == 0)
            && self.records_size() <= MAX_RECORDS
            && self.owner.as_ref().is_none_or(owners)
            && self.records.iter().all(|it| kept(&it.key, &it.value));
        valid.then_some(()).ok_or_else(invalid)
    }
}

#[cfg(test)]
#[path = "archive_extras/tests/headers.rs"]
mod tests;
