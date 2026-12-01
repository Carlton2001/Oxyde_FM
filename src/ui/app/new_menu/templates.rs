//! The rows of the user's templates folder, then KDE's templates under Plasma, then
//! the entry that opens the templates folder.

use super::{Action, Row, Source};
use crate::ui::components::dropdown::IconName;
use crate::ui::components::icons::{IconType, get_icon_type};
use oxyde_lib::platform::{DocumentTemplate, platform};

pub(super) fn load_rows(source: &Source) -> Vec<Row> {
    let templates = platform().document_templates(source.hidden);
    let mut rows = document_rows(templates.entries);
    let desktop_rows = document_rows(templates.desktop_entries);
    // Dolphin separates the templates folder from KDE's own.
    if !rows.is_empty() && !desktop_rows.is_empty() {
        rows.push(separator());
    }
    rows.extend(desktop_rows);
    if let Some(folder) = templates.folder {
        if !rows.is_empty() {
            rows.push(separator());
        }
        rows.push(Row {
            label: String::new(),
            icon: IconName::FolderOpen,
            action: Action::OpenFolder(folder.into()),
        });
    }
    rows
}

fn separator() -> Row {
    Row {
        label: String::new(),
        icon: IconName::Separator,
        action: Action::Separator,
    }
}

fn document_rows(templates: Vec<DocumentTemplate>) -> Vec<Row> {
    templates
        .into_iter()
        .map(|template| match template {
            DocumentTemplate::File { label, path, name } => Row {
                icon: IconName::FileType {
                    path: path.to_string_lossy().into_owned(),
                    icon: get_icon_type(&name, false, None, false, false),
                    system: false,
                },
                label,
                action: Action::Document {
                    path: path.into(),
                    name: name.into(),
                },
            },
            DocumentTemplate::Folder { label, entries } => Row {
                label,
                icon: IconName::FileType {
                    path: String::new(),
                    icon: IconType::Folder,
                    system: false,
                },
                action: Action::Folder(document_rows(entries).into()),
            },
        })
        .collect()
}
