//! Fields read from the content of files, by the isolated preview worker.
use oxyde_lib::commands::batch_rename::{readable, Field, Media};
use oxyde_lib::platform::platform;
use oxyde_preview::utils::file_metadata::FileMetadata;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn read_media(path: &Path) -> Media {
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    if !readable(&extension.to_ascii_lowercase()) {
        return Media::Unsupported;
    }
    let reply = platform()
        .run_preview_worker("file-metadata", path)
        .and_then(|bytes| {
            let data: FileMetadata = serde_json::from_slice(&bytes)?;
            data.validate()?;
            Ok(data)
        });
    match reply {
        Ok(data) if data.known => Media::Read(fields(data)),
        Ok(_) => Media::Unsupported,
        Err(error) => Media::Failed(error.to_string()),
    }
}

fn fields(data: FileMetadata) -> BTreeMap<Field, String> {
    let mut fields = BTreeMap::new();
    let mut utc = None;
    for (name, value) in data.tags {
        if name == "taken_utc" {
            utc = Some(value);
        } else if let Ok(field) = serde_json::from_value::<Field>(name.into()) {
            fields.insert(field, value);
        }
    }
    // Most videos only keep universal time: the worker may not know the local zone.
    if let Some(utc) = utc.filter(|_| !fields.contains_key(&Field::Taken)) {
        if let Ok(time) = chrono::NaiveDateTime::parse_from_str(&utc, "%Y-%m-%d %H:%M:%S") {
            let local = time.and_utc().with_timezone(&chrono::Local);
            fields.insert(Field::Taken, local.format("%Y-%m-%d %H:%M:%S").to_string());
        }
    }
    fields
}
