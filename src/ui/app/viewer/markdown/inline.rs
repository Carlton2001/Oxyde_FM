//! A block's text with its inline styles and the selection, plus the layers
//! drawn over it: subscripts and superscripts, and the links' hit areas.
use super::{
    parse::{Script, Span},
    selection,
};
use crate::ui::{
    app::viewer::Viewer,
    components::tooltip::{NativeTooltipExt, Tooltip},
    theme::OxydeTheme,
};
use gpui::{prelude::*, *};
use std::{ops::Range, sync::Arc};

pub(super) const MONOSPACE: &str = "JetBrains Mono";

struct ScriptRun {
    range: Range<usize>,
    style: HighlightStyle,
    superscript: bool,
    code: bool,
}

/// Styled text for `text`, a slice starting at `offset` of a block whose
/// spans and links are given in block offsets.
pub(super) struct Inline {
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    monospace: Vec<(Range<usize>, SharedString)>,
    scripts: Vec<ScriptRun>,
    links: Vec<(Range<usize>, Arc<str>)>,
}

impl Inline {
    pub(super) fn new(
        text: &str,
        offset: usize,
        spans: &[Span],
        links: &[(Range<usize>, Arc<str>)],
        selected: Option<Range<usize>>,
        theme: &OxydeTheme,
    ) -> Self {
        let end = offset + text.len();
        let local = |range: &Range<usize>| {
            let range = range.start.max(offset) - offset..range.end.min(end).max(offset) - offset;
            (range.start < range.end).then_some(range)
        };
        let mut scripts = Vec::new();
        let mut monospace: Vec<(Range<usize>, SharedString)> = Vec::new();
        let mut highlights = Vec::new();
        for span in spans {
            let Some(range) = local(&span.range) else {
                continue;
            };
            let syntax = if span.syntax != 0 {
                super::super::text::syntax_style(span.syntax, theme)
            } else {
                Default::default()
            };
            let mut style = HighlightStyle {
                color: syntax
                    .color
                    .or((span.link || span.code).then_some(theme.accent)),
                font_weight: span
                    .bold
                    .then_some(FontWeight::SEMIBOLD)
                    .or(syntax.font_weight),
                font_style: span
                    .italic
                    .then_some(FontStyle::Italic)
                    .or(syntax.font_style),
                // A tint of the text color stands out on any theme's background.
                background_color: if span.code {
                    Some(theme.text.opacity(0.08))
                } else {
                    span.mark.then_some(theme.warning_background)
                },
                underline: span.underline.then_some(UnderlineStyle {
                    thickness: px(1.0),
                    ..Default::default()
                }),
                strikethrough: span.strike.then_some(StrikethroughStyle {
                    thickness: px(1.0),
                    color: None,
                }),
                ..Default::default()
            };
            if span.code {
                match monospace.last_mut() {
                    Some((last, _)) if last.end == range.start => last.end = range.end,
                    _ => monospace.push((range.clone(), MONOSPACE.into())),
                }
            }
            if let Some(script) = span.script {
                // Painted small by the overlay; the run keeps its place, unseen.
                scripts.push(ScriptRun {
                    range: range.clone(),
                    style,
                    superscript: script == Script::Super,
                    code: span.code,
                });
                // A transparent color would blend into the text's: fade it out.
                style.fade_out = Some(1.0);
                style.underline = None;
                style.strikethrough = None;
            }
            highlights.push((range, style));
        }
        let highlights = selection::with_selection(
            highlights,
            selected.and_then(|range| local(&range)),
            theme.accent.opacity(0.35),
        );
        let links = links
            .iter()
            .filter_map(|(range, destination)| Some((local(range)?, destination.clone())))
            .collect();
        Self {
            text: text.to_owned().into(),
            highlights,
            monospace,
            scripts,
            links,
        }
    }

    /// The text and the layout its pointer handlers hit-test, then the
    /// element with its overlays.
    pub(super) fn build(
        self,
        id: impl Into<ElementId>,
        handle: &WeakEntity<Viewer>,
    ) -> (TextLayout, AnyElement) {
        let text = StyledText::new(self.text.clone())
            .with_highlights(self.highlights)
            .with_font_family_overrides(self.monospace);
        let layout = text.layout().clone();
        if self.scripts.is_empty() && self.links.is_empty() {
            return (layout, text.into_any_element());
        }
        let element = div()
            .id(id)
            .relative()
            .child(text)
            .when(!self.scripts.is_empty(), |element| {
                element.child(script_overlay(layout.clone(), self.text, self.scripts))
            })
            .when(!self.links.is_empty(), |element| {
                element.child(link_overlay(layout.clone(), self.links, handle.clone()))
            })
            .into_any_element();
        (layout, element)
    }
}

/// Subscripts and superscripts at 70 %, below or above the line, like MDen.
fn script_overlay(layout: TextLayout, text: SharedString, runs: Vec<ScriptRun>) -> AnyElement {
    canvas(
        |_, window: &mut Window, _| window.text_style(),
        move |_, base, window, cx| {
            let line_height = layout.line_height();
            let font_size = base.font_size.to_pixels(window.rem_size());
            for run in &runs {
                let mut style = base.clone().highlight(run.style);
                if run.code {
                    style.font_family = MONOSPACE.into();
                }
                for (offset, character) in text[run.range.clone()].char_indices() {
                    if character == '\n' {
                        continue;
                    }
                    let Some(mut position) = layout.position_for_index(run.range.start + offset)
                    else {
                        continue;
                    };
                    position.y += font_size * if run.superscript { -0.22 } else { 0.23 };
                    let glyph: SharedString = character.to_string().into();
                    let line = window.text_system().shape_line(
                        glyph,
                        font_size * 0.7,
                        &[style.to_run(character.len_utf8())],
                        None,
                    );
                    let _ = line.paint(position, line_height, TextAlign::Left, None, window, cx);
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// A hit area over each wrapped piece of each link: a click follows it, the
/// pointer turns into a hand and a tooltip names the destination.
fn link_overlay(
    layout: TextLayout,
    links: Vec<(Range<usize>, Arc<str>)>,
    handle: WeakEntity<Viewer>,
) -> AnyElement {
    canvas(
        move |_, window, cx| {
            let bounds = layout.bounds();
            let line_height = layout.line_height();
            let align = window.text_style().text_align;
            let mut fragments = Vec::new();
            let mut y = bounds.top();
            let mut start = 0;
            for line in layout.line_layouts() {
                let unwrapped = &line.unwrapped_layout;
                let mut row_start = 0;
                let row_ends = line
                    .wrap_boundaries()
                    .iter()
                    .map(|boundary| line.runs()[boundary.run_ix].glyphs[boundary.glyph_ix].index);
                for row_end in row_ends.chain([line.len()]) {
                    let left = unwrapped.x_for_index(row_start);
                    let right = unwrapped.x_for_index(row_end);
                    let spare = bounds.size.width - (right - left);
                    let shift = match align {
                        TextAlign::Left => Pixels::ZERO,
                        TextAlign::Center => spare / 2.0,
                        TextAlign::Right => spare,
                    };
                    let (from, to) = (start + row_start, start + row_end);
                    let first = links.partition_point(|(range, _)| range.end <= from);
                    for (range, destination) in links[first..]
                        .iter()
                        .take_while(|(range, _)| range.start < to)
                    {
                        let x1 = unwrapped.x_for_index(range.start.max(from) - start);
                        let x2 = unwrapped.x_for_index(range.end.min(to) - start);
                        let width = (x2 - x1).abs();
                        if width <= Pixels::ZERO {
                            continue;
                        }
                        let origin = point(bounds.left() + shift + x1.min(x2) - left, y);
                        let follow = handle.clone();
                        let target = destination.clone();
                        let mut hit = div()
                            .id(("viewer-markdown-link", fragments.len()))
                            .w(width)
                            .h(line_height)
                            .cursor(CursorStyle::PointingHand)
                            .fixed_tooltip(Tooltip::text(SharedString::from(
                                destination.to_string(),
                            )))
                            // A press on a link follows it; it never starts a selection.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, _, cx| {
                                let _ = follow.update(cx, |viewer, cx| {
                                    viewer.follow_markdown_link(&target, cx)
                                });
                            })
                            .into_any_element();
                        hit.layout_as_root(
                            size(width, line_height).map(AvailableSpace::Definite),
                            window,
                            cx,
                        );
                        hit.prepaint_at(origin, window, cx);
                        fragments.push(hit);
                    }
                    row_start = row_end;
                    y += line_height;
                }
                start += line.len() + 1;
            }
            fragments
        },
        |_, fragments, window, cx| {
            for mut fragment in fragments {
                fragment.paint(window, cx);
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}
