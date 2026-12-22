//! The names the user gives volumes in Oxyde, read wherever a volume is named.
use std::collections::BTreeMap;

/// Names by filesystem UUID, as saved in `AppConfig::volume_names`.
#[derive(Clone, Default)]
pub struct VolumeNames(pub BTreeMap<String, String>);

impl gpui::Global for VolumeNames {}

/// The name the user gave the volume `id`, if any.
pub fn given_volume_name<'a>(id: Option<&str>, cx: &'a gpui::App) -> Option<&'a str> {
    cx.try_global::<VolumeNames>()?
        .0
        .get(id?)
        .map(String::as_str)
}
