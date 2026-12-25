//! What the tabs of quick, advanced and duplicate searches share: paths told from the folders
//! searched, a text and folders that narrow what was found, and what the navigation bar holds
//! in place of a path.
mod actions;
mod field;
mod folders;
mod found;
mod navigation_bar;
mod text;
mod tree;
mod view;

pub(in crate::app) use navigation_bar::SearchSummary;

pub(crate) use folders::{
    is_ignored, location_name, shared_folder, Folder, FolderCounts, ResultFolders, Roots,
};
pub(crate) use text::Text;
pub(crate) use tree::FolderTree;
pub(crate) use view::{ResultsFilter, ResultsMatcher, ResultsView};

use super::OxydeApp;
use folders::within;
