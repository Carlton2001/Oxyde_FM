//! What the names of its photos tell of an iPhone's setting: one that converts them gives
//! its HEIC photos as JPEG, and names them so.

/// Files that tell enough without a HEIC photo, about two seconds of an iPhone's answers.
const ENOUGH: usize = 200;

pub fn is_original(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        extension.eq_ignore_ascii_case("heic") || extension.eq_ignore_ascii_case("heif")
    })
}

/// Whether the device gives its originals, by the names in its `folders`, asked for one after
/// the other until they tell. An iPhone that only takes JPEG photos is taken for one that
/// converts.
pub fn gives_originals(folders: impl IntoIterator<Item = Vec<String>>) -> bool {
    let mut seen = 0;
    for names in folders {
        if names.iter().any(|name| is_original(name)) {
            return true;
        }
        seen += names.len();
        if seen >= ENOUGH {
            return false;
        }
    }
    false
}

#[cfg(test)]
#[path = "tests/device_media.rs"]
mod tests;
