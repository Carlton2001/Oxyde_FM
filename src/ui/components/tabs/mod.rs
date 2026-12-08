pub(crate) mod scroll;
mod tab;
mod tab_bar;

#[cfg(target_os = "windows")]
pub use tab::TabDragShownElsewhere;
pub use tab::{Tab, TabDragPreview, TabIcon, TabPosition};
pub use tab_bar::TabBar;
