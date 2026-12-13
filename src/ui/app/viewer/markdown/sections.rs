//! Folding `<details>` sections and the front matter, and following links:
//! anchors scroll to their block, other destinations leave the document.
use super::{
    links::{slug, LinkAction},
    parse::{Block, Kind},
    Markdown,
};
use crate::ui::app::viewer::{content::Content, Viewer};
use gpui::*;

/// A section's parent and whether it is open, by section number.
pub(super) type Sections = Vec<(Option<u32>, bool)>;

/// Whether a closed section hides `block`. A summary shows when its own
/// section is closed, as long as the sections around it are open.
pub(super) fn hidden(sections: &Sections, block: &Block) -> bool {
    let mut section = match &block.kind {
        Kind::Summary(summary) => summary.parent,
        _ => block.section,
    };
    while let Some(id) = section {
        let Some(&(parent, open)) = sections.get(id as usize) else {
            return false;
        };
        if !open {
            return true;
        }
        section = parent;
    }
    false
}

/// Whether `block` lies in section `id`, however deep.
fn within(sections: &Sections, block: &Block, id: u32) -> bool {
    let mut section = block.section;
    while let Some(current) = section {
        if current == id {
            return true;
        }
        section = sections
            .get(current as usize)
            .and_then(|(parent, _)| *parent);
    }
    false
}

impl Markdown {
    /// Learns the sections that newly arrived blocks open.
    pub(super) fn register_sections(&mut self, blocks: &[Block]) {
        for block in blocks {
            if let Kind::Summary(section) = &block.kind {
                let index = section.id as usize;
                if self.sections.len() <= index {
                    self.sections.resize(index + 1, (None, false));
                }
                self.sections[index] = (section.parent, section.open);
            }
        }
    }

    pub(super) fn is_hidden(&self, block: &Block) -> bool {
        hidden(&self.sections, block)
    }

    fn set_section(&mut self, id: u32, open: bool) {
        let Some(entry) = self.sections.get_mut(id as usize) else {
            return;
        };
        if entry.1 == open {
            return;
        }
        entry.1 = open;
        let blocks = self.blocks.borrow();
        let Some(summary) = blocks
            .iter()
            .position(|block| matches!(&block.kind, Kind::Summary(section) if section.id == id))
        else {
            return;
        };
        let end = blocks[summary + 1..]
            .iter()
            .position(|block| !within(&self.sections, block, id))
            .map_or(blocks.len(), |offset| summary + 1 + offset);
        self.list.remeasure_items(summary..end);
    }

    /// Opens the sections around `index`, so that it shows.
    fn reveal(&mut self, index: usize) {
        let mut section = self
            .blocks
            .borrow()
            .get(index)
            .and_then(|block| block.section);
        while let Some(id) = section {
            self.set_section(id, true);
            section = self
                .sections
                .get(id as usize)
                .and_then(|(parent, _)| *parent);
        }
    }

    /// The block an anchor leads to: a heading slug, an `<a name>` or a footnote.
    fn anchor(&self, name: &str) -> Option<usize> {
        let blocks = self.blocks.borrow();
        let exact = blocks
            .iter()
            .position(|block| block.anchors.iter().any(|anchor| anchor == name));
        exact.or_else(|| {
            let wanted = slug(name);
            blocks.iter().position(|block| {
                block
                    .anchors
                    .iter()
                    .any(|anchor| anchor.eq_ignore_ascii_case(name) || *anchor == wanted)
            })
        })
    }
}

impl Viewer {
    pub(super) fn toggle_markdown_section(&mut self, id: u32, cx: &mut Context<Self>) {
        let Content::Markdown(document) = &mut self.content else {
            return;
        };
        let open = document
            .sections
            .get(id as usize)
            .is_some_and(|(_, open)| *open);
        document.set_section(id, !open);
        cx.notify();
    }

    pub(super) fn toggle_markdown_metadata(&mut self, index: usize, cx: &mut Context<Self>) {
        let Content::Markdown(document) = &mut self.content else {
            return;
        };
        document.metadata_open = !document.metadata_open;
        document.list.remeasure_items(index..index + 1);
        cx.notify();
    }

    /// A click on a rendered link.
    pub(in crate::ui::app::viewer) fn follow_markdown_link(
        &mut self,
        destination: &str,
        cx: &mut Context<Self>,
    ) {
        let document = self.file.as_ref().map_or("", |file| file.path.as_str());
        match LinkAction::parse(destination, document) {
            Some(LinkAction::Anchor(name)) => {
                let Content::Markdown(markdown) = &mut self.content else {
                    return;
                };
                let Some(index) = markdown.anchor(&name) else {
                    return;
                };
                markdown.reveal(index);
                markdown.list.scroll_to(ListOffset {
                    item_ix: index,
                    offset_in_item: px(0.0),
                });
                cx.notify();
            }
            Some(LinkAction::External(url)) => {
                // Deferred: opening updates every Viewer, this one included, which
                // is still being updated here.
                let owner = self.owner.clone();
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |app, cx| app.open_external_item(url, cx));
                });
            }
            Some(LinkAction::Local(path)) => {
                // Whether it is a folder is asked off the UI thread: it may be remote.
                let owner = self.owner.clone();
                let tab = self.source.tab.clone();
                let probe = path.clone();
                let folder = cx
                    .background_executor()
                    .spawn(async move { std::fs::metadata(&probe).map(|meta| meta.is_dir()) });
                cx.spawn(async move |_, cx| {
                    let Ok(folder) = folder.await else {
                        return;
                    };
                    let path = path.to_string_lossy().into_owned();
                    let _ = owner.update(cx, |app, cx| {
                        if folder {
                            app.open_in_tab(&tab, path, cx);
                        } else {
                            app.reveal_in_tab(&tab, path, cx);
                        }
                    });
                })
                .detach();
            }
            None => {}
        }
    }
}
