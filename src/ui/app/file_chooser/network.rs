//! The network in a file chooser: the neighborhood, a server, or a location GVfs lists
//! by its URI are browsed, as the main window browses them, but nothing listed there
//! can be chosen: only the folders of a mounted share.

/// The sidebar's Network place, the main window's path for it.
pub(super) const NEIGHBORHOOD: &str = "__network_vincinity__";

/// The neighborhood, a server, or a location GVfs lists by its URI: browsed, not chosen.
pub(super) fn is_network_location(path: &str) -> bool {
    path == NEIGHBORHOOD
        || oxyde_archive::commands::io::is_network_server(path)
        || crate::ui::platform::platform().is_remote_uri(path)
}

#[cfg(test)]
#[path = "tests/network.rs"]
mod tests;
