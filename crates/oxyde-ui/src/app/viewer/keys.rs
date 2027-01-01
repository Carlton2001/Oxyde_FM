//! Keys of the shown content, the keyboard's way to what the pointer does on it:
//! scrolling a text, a document, a PDF or a folder's tree, zooming an image, and
//! playing, seeking and setting the volume of a sound or a video.
use super::{content::Content, Viewer};
use gpui::{px, Context, Keystroke, ListOffset, ListState, Pixels};

/// What an arrow scrolls, about three lines of text.
const LINE: Pixels = px(48.0);
/// What Shift+Left and Shift+Right move a sound or a video by.
const SEEK_MS: u64 = 10_000;

impl Viewer {
    /// Plays a sound or a video, whose Space pauses and plays instead of closing.
    pub(super) fn plays_media(&self) -> bool {
        self.native_media || self.audio || self.media.is_some() || self.waits()
    }

    /// The content's key, before Left and Right step to the other files; true when
    /// the content took it.
    pub(super) fn content_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let key = keystroke.key.as_str();
        if self.plays_media() {
            return self.media_key(key, keystroke.modifiers.shift, cx);
        }
        // Plus takes Shift on many layouts.
        if matches!(self.content, Content::Image(..)) {
            return self.zoom_image_key(key, cx);
        }
        if keystroke.modifiers.shift {
            return false;
        }
        let Some(list) = self.scrolled_list() else {
            return false;
        };
        let page = (list.viewport_bounds().size.height - LINE).max(LINE);
        match key {
            "up" => list.scroll_by(-LINE),
            "down" => list.scroll_by(LINE),
            "pageup" => list.scroll_by(-page),
            "pagedown" => list.scroll_by(page),
            "home" => list.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.0),
            }),
            "end" => list.scroll_to_end(),
            _ => return false,
        }
        cx.notify();
        true
    }

    fn scrolled_list(&self) -> Option<&ListState> {
        match &self.content {
            Content::Text(text) => Some(&text.list),
            Content::Markdown(document) => Some(&document.list),
            Content::Pdf(pdf) => Some(&pdf.list),
            Content::Tree(tree) => Some(&tree.list),
            Content::Document(_, list, _) => Some(list),
            _ => None,
        }
    }

    /// Shift+Left and Shift+Right seek by ten seconds, Home goes back to the start,
    /// Up and Down set the volume, M mutes.
    fn media_key(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        match (key, shift) {
            ("left", true) => self.seek_media_by(-(SEEK_MS as i64), cx),
            ("right", true) => self.seek_media_by(SEEK_MS as i64, cx),
            ("home", false) => self.seek_media(0.0, cx),
            ("up", false) => self.step_volume(true, cx),
            ("down", false) => self.step_volume(false, cx),
            ("m", false) => self.toggle_mute(cx),
            _ => return false,
        }
        true
    }

    fn seek_media_by(&mut self, delta_ms: i64, cx: &mut Context<Self>) {
        let Some(media) = &self.media else { return };
        let duration = media.control.duration_ms();
        if duration == 0 {
            return;
        }
        let position = media.control.position_ms() as i64 + delta_ms;
        media
            .control
            .seek_exact(position.clamp(0, duration as i64) as u64);
        cx.notify();
    }
}
