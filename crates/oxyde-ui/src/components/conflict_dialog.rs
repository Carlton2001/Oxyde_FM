mod advanced;
mod comparison;
mod controls;
mod frame;
mod rules;

use advanced::render_advanced_body;
use comparison::render_comparison;
use controls::{edit, restore_focus, visible};
use frame::render_frame;

use crate::app::{OxydeApp, PendingFileOperation};
use crate::components::input::{InputAppearance, TextInput, TextInputOptions};
use crate::i18n::{FluentArgs, I18nContext, Message};
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::ConflictAction;
use std::collections::{HashMap, HashSet};

/// The dialog's buttons, Tab stops the arrows also go through within their row.
#[derive(Clone)]
struct ConflictButtons {
    skip: FocusHandle,
    keep: FocusHandle,
    replace: FocusHandle,
    cancel: FocusHandle,
    advanced: FocusHandle,
    skip_all: FocusHandle,
    keep_all: FocusHandle,
    replace_all: FocusHandle,
    back: FocusHandle,
    apply: FocusHandle,
}

impl ConflictButtons {
    fn new(cx: &mut App) -> Self {
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            skip: stop(),
            keep: stop(),
            replace: stop(),
            cancel: stop(),
            advanced: stop(),
            skip_all: stop(),
            keep_all: stop(),
            replace_all: stop(),
            back: stop(),
            apply: stop(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct ConflictDialogState {
    advanced: bool,
    width: f32,
    sidebar_width: f32,
    sidebar_resize: Option<(Point<Pixels>, f32)>,
    focus: Option<FocusHandle>,
    /// The filters' one Tab stop, whose arrows choose the filter.
    filters_focus: Option<FocusHandle>,
    buttons: Option<ConflictButtons>,
    selected: usize,
    filter: usize,
    query: String,
    input: Option<Entity<TextInput>>,
    collapsed: HashSet<String>,
    pub(crate) resolutions: HashMap<String, ConflictAction>,
    automatic: HashSet<String>,
    /// The folders the user keeps with another one, which take along all they hold.
    kept: HashSet<String>,
    opposite_initialized: bool,
    /// The advanced list, scrolled to the row the keyboard selects.
    list_scroll: UniformListScrollHandle,
    /// The shallowest conflict's depth, where the list's indentation starts: the conflicts
    /// do not change, and walking every path each frame cost most of a hover.
    depth: Option<usize>,
}

impl Default for ConflictDialogState {
    fn default() -> Self {
        Self {
            advanced: false,
            width: 52.0,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            sidebar_resize: None,
            focus: None,
            filters_focus: None,
            buttons: None,
            selected: 0,
            filter: 0,
            query: String::new(),
            input: None,
            collapsed: HashSet::new(),
            resolutions: HashMap::new(),
            automatic: HashSet::new(),
            kept: HashSet::new(),
            opposite_initialized: false,
            list_scroll: UniformListScrollHandle::new(),
            depth: None,
        }
    }
}
impl ConflictDialogState {
    pub(crate) fn is_advanced(&self) -> bool {
        self.advanced
    }
    pub(crate) fn reset_focus(&mut self) {
        self.focus = None;
    }
    pub(crate) fn focus_handle(&self) -> Option<FocusHandle> {
        self.focus.clone()
    }
}
pub(crate) fn render_conflict_dialog(
    pending_state: &mut PendingFileOperation,
    system: bool,
    simple_width: Option<Pixels>,
    window: &mut Window,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let pending = pending_state;
    if pending.dialog.focus.is_none() {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        pending.dialog.focus = Some(focus);
    }
    if pending.dialog.advanced && pending.dialog.input.is_none() {
        let h = handle.clone();
        let escape = handle.clone();
        let input = cx.new(|cx| {
            TextInput::new(
                cx,
                "",
                String::new(),
                move |text, _, cx| {
                    edit(&h, cx, |p| {
                        p.dialog.query = text.to_string();
                        let rows = visible(p);
                        if !rows.contains(&p.dialog.selected) {
                            if let Some(&i) = rows.first() {
                                p.dialog.selected = i;
                            }
                        }
                    })
                },
                |_, _| {},
                move |window, cx| {
                    escape.update(cx, |a, cx| a.cancel_pending_file_operation(cx));
                    restore_focus(&escape, window, cx);
                },
                |_, _, _, _, _| {},
                TextInputOptions {
                    appearance: InputAppearance::Embedded,
                    clearable: true,
                    search: true,
                    ..Default::default()
                },
                window,
            )
        });
        // Tab follows GPUI's order here, which reaches a field through its handle.
        let _ = input.read(cx).focus_handle.clone().tab_stop(true);
        pending.dialog.input = Some(input.clone());
    }
    if pending.dialog.advanced && pending.dialog.filters_focus.is_none() {
        pending.dialog.filters_focus = Some(cx.focus_handle().tab_stop(true));
    }
    let advanced = pending.dialog.advanced;
    let max_width = (crate::components::client_decorations::content_bounds(window)
        .size
        .width
        / window.rem_size())
    .max(2.0);
    pending.dialog.width = max_width;
    let width = pending.dialog.width.min(max_width);
    let sidebar_width = pending.dialog.sidebar_width.min(max_sidebar_width(width));
    if advanced && pending.dialog.depth.is_none() {
        let depth = pending
            .conflicts
            .iter()
            .map(|c| rules::ancestors(&c.source.path).count())
            .min();
        pending.dialog.depth = Some(depth.unwrap_or(0));
    }
    let rows = visible(pending);
    let current = &pending.conflicts[pending.dialog.selected];
    let buttons = pending
        .dialog
        .buttons
        .get_or_insert_with(|| ConflictButtons::new(cx))
        .clone();
    let comparison = render_comparison(pending, system, &handle, &buttons, cx);
    let body = if advanced {
        render_advanced_body(
            pending,
            system,
            sidebar_width,
            rows,
            comparison,
            &handle,
            window,
            cx,
        )
    } else {
        let mut body = div().flex().flex_col().gap(rems(0.75));
        let mut args = FluentArgs::new();
        args.set("name", current.name.clone());
        body = body
            .child(
                div()
                    .text_size(rems(0.9375))
                    .child(cx.i18n().text_with_args(Message::ConflictPrompt, &args)),
            )
            .child(comparison);
        body
    };
    render_frame(pending, body, simple_width, &buttons, handle, window, cx)
}

/// The advanced view's list width at first, and after a double click on its edge, in rems.
const DEFAULT_SIDEBAR_WIDTH: f32 = 25.0;
/// The narrowest the advanced view's list gets, in rems.
const MIN_SIDEBAR_WIDTH: f32 = 10.0;
/// The narrowest the comparison beside it gets, in rems: a card's metadata line
/// (label, date and time) beside the icon, in every language's default format.
const MIN_DETAIL_WIDTH: f32 = 27.0;

/// The widest the list may be in a window `width` rems wide, keeping the comparison's minimum.
fn max_sidebar_width(width: f32) -> f32 {
    (width - MIN_DETAIL_WIDTH).max(MIN_SIDEBAR_WIDTH)
}
