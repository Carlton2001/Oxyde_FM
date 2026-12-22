use super::placement::PreviewTooltip;
use super::position::CursorTooltip;
use super::{DriveTooltip, DuplicateResultTooltip, Tooltip};
use crate::ui::format::{format_date, format_size};
use crate::ui::i18n::{FluentArgs, I18nContext, Message};
use crate::ui::scale::rem_pixels;
use crate::ui::theme::OxydeTheme;
use gpui::prelude::FluentBuilder;
use gpui::*;
use unicode_segmentation::UnicodeSegmentation;

const ITEM_MINIMUM_WIDTH: Rems = rems(14.0);
const ITEM_MAXIMUM_WIDTH: Rems = rems(30.0);
/// Labels and notices wrap past this width, a comfortable reading measure.
const PLAIN_MAXIMUM_WIDTH: Rems = rems(24.0);
/// The interface's text size: a tooltip reads like the control it describes.
pub(crate) const TITLE_SIZE: Rems = rems(0.8125);
/// Details, shortcuts and locations under a title.
pub(crate) const DETAIL_SIZE: Rems = rems(0.75);

/// The floating frame every tooltip and the drag ghost share with the menus.
pub(crate) fn frame(theme: OxydeTheme) -> Div {
    div()
        .bg(theme.menu_surface)
        .border(rems(0.0625))
        .border_color(theme.menu_border)
        .rounded(rems(0.5))
        .shadow(tooltip_shadow())
}

const LINE_BREAKS: [char; 2] = ['\n', '\r'];

/// Measures `text` as Inter at `size` and `weight`, before layout decides any width.
fn shape(window: &Window, text: &SharedString, size: Rems, weight: FontWeight) -> ShapedLine {
    // A file name may hold a line break, which a shaped line must not: a space of the
    // same length keeps every byte index valid for the caller's ranges.
    let text = &if text.contains(LINE_BREAKS) {
        SharedString::from(text.replace(LINE_BREAKS, " "))
    } else {
        text.clone()
    };
    let mut font = window.text_style().font();
    font.family = "Inter".into();
    font.weight = weight;
    window.text_system().shape_line(
        text.clone(),
        rem_pixels(size),
        &[TextRun {
            len: text.len(),
            font,
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }],
        None,
    )
}

/// [`ShapedLine::x_for_index`] answered from a table built once: the wrapping asks it
/// for each grapheme, and each of its calls walks the glyphs from the start.
fn glyph_positions(line: &ShapedLine) -> impl Fn(usize) -> f32 {
    let glyphs = line
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter())
        .map(|glyph| (glyph.index, glyph.position.x.as_f32()));
    positions(glyphs.collect(), line.width.as_f32())
}

/// `glyphs` as (byte index, x) in shaping order, `width` past the last one.
fn positions(mut glyphs: Vec<(usize, f32)>, width: f32) -> impl Fn(usize) -> f32 {
    // The highest index reached so far: glyphs out of byte order still find, as
    // `x_for_index` does, the first glyph at or past the index.
    let mut reached = 0;
    for (index, _) in &mut glyphs {
        reached = reached.max(*index);
        *index = reached;
    }
    let table = glyphs;
    move |index| {
        table
            .get(table.partition_point(|(reached, _)| *reached < index))
            .map_or(width, |(_, x)| *x)
    }
}

#[cfg(test)]
#[path = "presentation/tests/positions.rs"]
mod positions_tests;

fn filename_line_ranges(
    name: &str,
    width: f32,
    x_for_index: impl Fn(usize) -> f32,
) -> Vec<std::ops::Range<usize>> {
    text_line_ranges(name, width, true, x_for_index)
}

fn text_line_ranges(
    name: &str,
    width: f32,
    preserve_extension: bool,
    x_for_index: impl Fn(usize) -> f32,
) -> Vec<std::ops::Range<usize>> {
    let extension = name
        .rfind('.')
        .filter(|index| preserve_extension && *index > 0 && *index + 1 < name.len());
    let mut ranges = Vec::new();
    let mut start = 0;
    let mut end = 0;
    for next in name
        .grapheme_indices(true)
        .map(|(index, grapheme)| index + grapheme.len())
        .filter(|next| !extension.is_some_and(|extension| *next > extension && *next < name.len()))
    {
        if end > start && x_for_index(next) - x_for_index(start) > width {
            ranges.push(start..end);
            start = end;
        }
        end = next;
    }
    ranges.push(start..name.len());
    ranges
}

fn location_line_ranges(
    text: &str,
    width: f32,
    x_for_index: impl Fn(usize) -> f32,
) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = start;
        let mut boundary = None;
        for (index, grapheme) in text[start..].grapheme_indices(true) {
            let next = start + index + grapheme.len();
            if end > start && x_for_index(next) - x_for_index(start) > width {
                break;
            }
            end = next;
            if matches!(grapheme, "\\" | "/" | " ") {
                boundary = Some(end);
            }
        }
        if end < text.len() {
            end = boundary.filter(|end| *end > start).unwrap_or(end);
        }
        ranges.push(start..end);
        start = end;
    }
    ranges
}

#[cfg(test)]
mod filename_tests {
    use super::filename_line_ranges;
    use unicode_segmentation::UnicodeSegmentation;

    #[test]
    fn search_location_wraps_long_paths_without_truncating_unicode_or_dotted_folders() {
        let path = r"\\serveur\Été👩‍💻\dossier.trèslongsansespaces\sous-dossier";
        let ranges = super::location_line_ranges(path, 8.0, |index| {
            path[..index].graphemes(true).count() as f32
        });
        let lines: Vec<_> = ranges.into_iter().map(|range| &path[range]).collect();
        assert_eq!(lines.concat(), path);
        assert!(lines.iter().all(|line| line.graphemes(true).count() <= 8));
    }

    #[test]
    fn location_wrap_prefers_directory_boundaries() {
        let text = r"Emplacement : C:\Users\Biluf\Downloads\zed-1.21.0\crates\gpui\examples";
        let ranges =
            super::location_line_ranges(text, (text.len() - 7) as f32, |index| index as f32);
        let lines: Vec<_> = ranges.into_iter().map(|range| &text[range]).collect();
        assert_eq!(lines.concat(), text);
        assert_eq!(lines.last(), Some(&"examples"));
    }

    /// Workgroup and location come from the Windows Shell.
    #[cfg(target_os = "windows")]
    #[test]
    fn network_tooltips_show_only_available_network_properties() {
        let file = oxyde_platform_api::models::FileEntry {
            name: "PC".into(),
            path: "\\\\PC".into(),
            network_details: Some(oxyde_platform_api::models::file_entry::NetworkDetails {
                category: "Computer".into(),
                workgroup: "WORKGROUP".into(),
                location: "Bbox-445D52D4".into(),
                recent: false,
            }),
            ..Default::default()
        };
        for language in [
            crate::ui::i18n::Language::French,
            crate::ui::i18n::Language::English,
        ] {
            let i18n = crate::ui::i18n::I18n::for_language(language);
            let lines = super::network_tooltip_lines(&file, &i18n);
            assert_eq!(lines.len(), 3);
            assert!(lines[0].contains("Computer"));
            assert!(lines[1].contains("WORKGROUP"));
            assert!(lines[2].contains("Bbox-445D52D4"));
            assert!(lines.iter().all(|line| !line.starts_with("Type")));
            let mut device = file.clone();
            device.network_details = None;
            assert_eq!(super::network_tooltip_lines(&device, &i18n).len(), 1);
        }
    }

    #[test]
    fn wraps_without_losing_text_or_splitting_the_extension() {
        for name in [
            "long_filename_without_spaces.pdf",
            "archive.tar.gz",
            "été👩‍💻_document.docx",
            ".gitignore",
            "",
        ] {
            let ranges = filename_line_ranges(name, 8.0, |index| {
                name[..index].graphemes(true).count() as f32
            });
            let lines: Vec<_> = ranges.iter().map(|range| &name[range.clone()]).collect();
            assert_eq!(lines.concat(), name);
            if let Some(dot) = name.rfind('.').filter(|index| *index > 0) {
                assert!(lines.last().unwrap().ends_with(&name[dot..]));
            }
            for range in ranges {
                assert!(
                    range.start == 0
                        || name
                            .grapheme_indices(true)
                            .any(|(index, _)| index == range.start)
                );
            }
        }
    }

    #[test]
    fn wider_bubble_keeps_the_full_name_on_two_lines() {
        let name = "abcdefghijklmnop.pdf";
        let measure = |index| index as f32;
        assert!(filename_line_ranges(name, 8.0, measure).len() > 2);
        assert_eq!(filename_line_ranges(name, 10.0, measure).len(), 2);
    }
}

fn drive_usage(total: u64, free: u64) -> Option<(u64, f32)> {
    (total > 0).then(|| {
        let used = total.saturating_sub(free);
        (used, (used as f64 / total as f64) as f32)
    })
}

fn ring_sector(
    center: Point<Pixels>,
    radius: f32,
    inner: f32,
    start: f32,
    end: f32,
) -> Option<Path> {
    if end <= start {
        return None;
    }
    let steps = ((end - start) * 32.0).ceil().max(1.0) as usize;
    let vertex = |radius: f32, angle: f32| {
        center + point(px(radius * angle.cos()), px(radius * angle.sin()))
    };
    let mut path = PathBuilder::fill();
    path.move_to(vertex(radius, start));
    for index in 1..=steps {
        path.line_to(vertex(
            radius,
            start + (end - start) * index as f32 / steps as f32,
        ));
    }
    for index in (0..=steps).rev() {
        path.line_to(vertex(
            inner,
            start + (end - start) * index as f32 / steps as f32,
        ));
    }
    path.close();
    path.build().ok()
}

impl Render for DriveTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *OxydeTheme::global(cx);
        let usage = drive_usage(self.drive.total_bytes, self.drive.free_bytes);
        let mut body = div().flex().flex_col().items_center().gap(rems(0.5)).child(
            div()
                .max_w(rems(18.0))
                .text_size(TITLE_SIZE)
                .font_weight(FontWeight::MEDIUM)
                .child(self.name.clone()),
        );
        // Windows names include the drive letter; Linux names omit the mount point.
        let path_in_name = cfg!(target_os = "windows");
        if !path_in_name {
            body = body.child(
                div()
                    .max_w(rems(18.0))
                    .text_size(DETAIL_SIZE)
                    .text_color(theme.text_muted)
                    .child(self.drive.path.clone()),
            );
        }
        if let Some((used, ratio)) = usage {
            let usage_color =
                theme.drive_usage_color(self.drive.total_bytes, self.drive.free_bytes);
            let chart = canvas(
                |bounds, _, _| bounds,
                move |_, bounds, window, _| {
                    let center = bounds.center();
                    let radius = bounds.size.width.as_f32() * 0.43;
                    let inner = radius * 0.68;
                    let start = -std::f32::consts::FRAC_PI_2;
                    let split = start + std::f32::consts::TAU * ratio;
                    let end = start + std::f32::consts::TAU;
                    for (from, to, color) in
                        [(start, split, usage_color), (split, end, theme.border)]
                    {
                        if let Some(path) = ring_sector(center, radius, inner, from, to) {
                            window.paint_path(path, color);
                        }
                    }
                },
            )
            .absolute()
            .inset_0();
            let mut args = FluentArgs::new();
            args.set(
                "used",
                format_size(used, false, false, cx.i18n().language()),
            );
            args.set(
                "total",
                format_size(self.drive.total_bytes, false, false, cx.i18n().language()),
            );
            body = body
                .child(
                    div()
                        .relative()
                        .size(rems(4.75))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(chart)
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{}%", (ratio * 100.0).round() as u32)),
                        ),
                )
                .child(
                    div()
                        .text_size(DETAIL_SIZE)
                        .text_color(theme.text_muted)
                        .child(cx.i18n().text_with_args(Message::DriveTooltipUsage, &args)),
                );
        } else if path_in_name {
            body = body.child(
                div()
                    .text_size(DETAIL_SIZE)
                    .text_color(theme.text_muted)
                    .child(self.drive.path.clone()),
            );
        }
        CursorTooltip::new(
            frame(theme)
                .text_color(theme.text)
                .font_family("Inter")
                .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
                .px(rems(0.75))
                .py(rems(0.5))
                .child(body)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod drive_usage_tests {
    #[test]
    fn drive_usage_handles_empty_full_unknown_and_inconsistent_capacity() {
        assert_eq!(super::drive_usage(0, 0), None);
        assert_eq!(super::drive_usage(100, 100), Some((0, 0.0)));
        assert_eq!(super::drive_usage(100, 0), Some((100, 1.0)));
        assert_eq!(super::drive_usage(100, 200), Some((0, 0.0)));
        let (used, ratio) = super::drive_usage(100, 21).unwrap();
        assert_eq!(used, 79);
        assert!((ratio - 0.79).abs() < 0.0001);
    }
}

impl Render for DuplicateResultTooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *OxydeTheme::global(cx);
        let width = rem_pixels(rems(26.5))
            .min((window.viewport_size().width - rem_pixels(rems(2.0))).max(px(1.0)));
        let content_width = (width - rem_pixels(rems(1.625))).as_f32().max(1.0);
        let wrap = |text: SharedString, size: Rems, weight: FontWeight, location: bool| {
            let line = shape(window, &text, size, weight);
            let ranges = if location {
                location_line_ranges(&text, content_width, glyph_positions(&line))
            } else {
                text_line_ranges(&text, content_width, false, glyph_positions(&line))
            };
            ranges
                .into_iter()
                .map(|range| text[range].to_string())
                .collect::<Vec<_>>()
        };
        let mut args = FluentArgs::new();
        args.set("value", self.location.as_str());
        let location = cx.i18n().text_with_args(Message::TooltipLocation, &args);
        frame(theme)
            .w(width)
            .max_w(width)
            .px(rems(0.75))
            .py(rems(0.5))
            .font_family("Inter")
            .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
            .line_height(relative(1.25))
            .flex()
            .flex_col()
            .gap(rems(0.5))
            .child(
                div()
                    .text_size(TITLE_SIZE)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .children(
                        wrap(self.name.clone(), TITLE_SIZE, FontWeight::MEDIUM, false)
                            .into_iter()
                            .map(|line| div().whitespace_nowrap().child(line)),
                    ),
            )
            .child(
                div()
                    .text_size(DETAIL_SIZE)
                    .text_color(theme.text_muted)
                    .children(
                        wrap(
                            location,
                            DETAIL_SIZE,
                            crate::ui::style::DEFAULT_FONT_WEIGHT,
                            true,
                        )
                        .into_iter()
                        .map(|line| div().whitespace_nowrap().child(line)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rems(0.375))
                    .text_size(DETAIL_SIZE)
                    .text_color(theme.accent)
                    .child(cx.i18n().text(Message::DuplicateGoToFolder))
                    .child(
                        svg()
                            .path("icons/folder-search.svg")
                            .size(rems(0.875))
                            .text_color(theme.accent),
                    ),
            )
    }
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *OxydeTheme::global(cx);
        let chrome = rem_pixels(rems(1.625));
        let shortcut_gap = rems(0.75);
        // Pane items share one envelope, with or without a preview; other tooltips keep 40rem.
        let width_limit = rem_pixels(if self.file_info.is_some() {
            ITEM_MAXIMUM_WIDTH
        } else {
            PLAIN_MAXIMUM_WIDTH
        });
        // A title over details reads as a heading; a lone label reads like the interface.
        let title_weight =
            if self.file_info.is_some() || self.meta.is_some() || self.secondary_action.is_some() {
                FontWeight::MEDIUM
            } else {
                crate::ui::style::DEFAULT_FONT_WEIGHT
            };
        let media_width = self.preview_view.clone().and_then(|preview| {
            preview.update(cx, |preview, cx| {
                if matches!(preview.data, Some(super::PreviewData::Text(_))) {
                    Some(rem_pixels(super::preview::TEXT_PREVIEW_WIDTH))
                } else {
                    preview
                        .loaded_image(window, cx)
                        .map(|(image, natural_size)| {
                            preview
                                .preferred_size(&image, natural_size, width_limit - chrome)
                                .width
                        })
                }
            })
        });
        let maximum_width = if self.native_presentation {
            width_limit
        } else {
            width_limit.min((window.viewport_size().width - rem_pixels(rems(2.0))).max(px(1.0)))
        };
        let mut tooltip_width = maximum_width;
        let mut meta_lines: Option<Vec<SharedString>> = None;
        let mut body_lines: Vec<SharedString> = Vec::new();
        let mut notice_lines: Vec<SharedString> = Vec::new();
        let title_lines: Vec<SharedString> = if let Some(info) = &self.file_info {
            // One rule for every line: the widest line or preview sets the width
            // within [14rem, 30rem]; a line wider than that wraps, never truncates.
            let shape = |text: &SharedString, size: Rems, weight: FontWeight| {
                shape(window, text, size, weight)
            };
            let title = shape(&self.title, TITLE_SIZE, title_weight);
            let body: Vec<SharedString> = if let Some(file) = &info.network {
                network_tooltip_lines(file, cx.i18n())
            } else {
                file_detail_lines(info, cx)
                    .into_iter()
                    .chain(info.location.clone())
                    .chain(info.extra.iter().cloned())
                    .collect()
            };
            let shaped: Vec<_> = body
                .iter()
                .map(|text| {
                    (
                        text,
                        shape(text, DETAIL_SIZE, crate::ui::style::DEFAULT_FONT_WEIGHT),
                    )
                })
                .collect();
            let notice_chrome = rem_pixels(rems(0.875)); // 2 x padding + 2 x border.
            let notice: Vec<_> = info
                .notice
                .iter()
                .map(|text| {
                    (
                        text,
                        shape(text, DETAIL_SIZE, crate::ui::style::DEFAULT_FONT_WEIGHT),
                    )
                })
                .collect();
            let natural = shaped
                .iter()
                .fold(title.width, |width, (_, line)| width.max(line.width))
                .max(notice.iter().fold(px(0.0), |width, (_, line)| {
                    width.max(line.width + notice_chrome)
                }))
                .max(media_width.unwrap_or(px(0.0)));
            // The slack absorbs layout rounding so a fitting line never wraps.
            tooltip_width = (natural + px(1.0) + chrome)
                .max(rem_pixels(ITEM_MINIMUM_WIDTH))
                .min(maximum_width);
            let content = (tooltip_width - chrome - px(1.0)).as_f32().max(1.0);
            body_lines = shaped
                .iter()
                .flat_map(|(text, line)| {
                    location_line_ranges(text, content, glyph_positions(line))
                        .into_iter()
                        .map(|range| SharedString::from(text[range].to_string()))
                })
                .collect();
            notice_lines = notice
                .iter()
                .flat_map(|(text, line)| {
                    location_line_ranges(
                        text,
                        (content - notice_chrome.as_f32()).max(1.0),
                        glyph_positions(line),
                    )
                    .into_iter()
                    .map(|range| SharedString::from(text[range].to_string()))
                })
                .collect();
            filename_line_ranges(&self.title, content, glyph_positions(&title))
                .into_iter()
                .map(|range| self.title[range].to_string().into())
                .collect()
        } else if self.wrap_title {
            // Text shaping takes one line at a time: the label's own breaks stay, and each
            // paragraph wraps on its own.
            let paragraphs: Vec<(SharedString, ShapedLine)> = self
                .title
                .lines()
                .map(|paragraph| {
                    let paragraph = SharedString::from(paragraph.to_owned());
                    let line = shape(window, &paragraph, TITLE_SIZE, title_weight);
                    (paragraph, line)
                })
                .collect();
            let natural = paragraphs
                .iter()
                .fold(px(0.0), |width, (_, line)| width.max(line.width));
            tooltip_width = (natural + chrome + px(1.0)).min(maximum_width);
            let content = (tooltip_width - chrome - px(1.0)).as_f32().max(1.0);
            paragraphs
                .iter()
                .flat_map(|(paragraph, line)| {
                    let lines: Vec<SharedString> =
                        location_line_ranges(paragraph, content, glyph_positions(line))
                            .into_iter()
                            .map(|range| SharedString::from(paragraph[range].to_string()))
                            .collect();
                    // An empty paragraph keeps its blank line.
                    if lines.is_empty() {
                        vec![SharedString::default()]
                    } else {
                        lines
                    }
                })
                .collect()
        } else if let Some((label, shortcut)) = &self.secondary_action {
            let width = |text: &SharedString, size: Rems, weight: FontWeight| {
                shape(window, text, size, weight).width
            };
            let title = width(&self.title, TITLE_SIZE, title_weight)
                + self.shortcut.as_ref().map_or(px(0.0), |shortcut| {
                    rem_pixels(shortcut_gap)
                        + width(shortcut, DETAIL_SIZE, crate::ui::style::DEFAULT_FONT_WEIGHT)
                });
            let action = width(label, TITLE_SIZE, crate::ui::style::DEFAULT_FONT_WEIGHT)
                + rem_pixels(rems(0.75))
                + width(shortcut, DETAIL_SIZE, crate::ui::style::DEFAULT_FONT_WEIGHT);
            tooltip_width = (title.max(action) + chrome + px(1.0)).min(maximum_width);
            vec![self.title.clone()]
        } else if let Some(meta) = &self.meta {
            // Resolve the width before laying out percentage-width flex rows.
            // Standalone tooltips must not inherit a host row's line height.
            let title_width = shape(window, &self.title, TITLE_SIZE, title_weight).width;
            let shortcut_width = self.shortcut.as_ref().map_or(px(0.0), |shortcut| {
                rem_pixels(shortcut_gap)
                    + shape(
                        window,
                        shortcut,
                        DETAIL_SIZE,
                        crate::ui::style::DEFAULT_FONT_WEIGHT,
                    )
                    .width
            });
            let shaped_meta: Vec<_> = meta
                .lines()
                .map(|line| {
                    (
                        line.to_owned(),
                        shape(
                            window,
                            &line.to_owned().into(),
                            DETAIL_SIZE,
                            crate::ui::style::DEFAULT_FONT_WEIGHT,
                        ),
                    )
                })
                .collect();
            let meta_width = shaped_meta
                .iter()
                .fold(px(0.0), |width, (_, line)| width.max(line.width));
            // The slack absorbs layout rounding so a fitting line never wraps.
            tooltip_width = ((title_width + shortcut_width).max(meta_width) + chrome + px(1.0))
                .min(maximum_width);
            let content_width = (tooltip_width - chrome - px(1.0)).as_f32().max(1.0);
            meta_lines = Some(
                shaped_meta
                    .iter()
                    .flat_map(|(text, line)| {
                        location_line_ranges(text, content_width, glyph_positions(line))
                            .into_iter()
                            .map(|range| SharedString::from(text[range].to_string()))
                    })
                    .collect(),
            );
            vec![self.title.clone()]
        } else {
            vec![self.title.clone()]
        };
        // A line sets its baseline at (height + ascent - descent) / 2: from the label's top, this
        // line height puts the smaller shortcut on the label's baseline, layout snapping aside.
        let label_height = rem_pixels(TITLE_SIZE) * 1.25;
        let shortcut_height =
            |label: &SharedString, weight: FontWeight, shortcut: &SharedString| {
                let (label, shortcut) = (
                    shape(window, label, TITLE_SIZE, weight),
                    shape(
                        window,
                        shortcut,
                        DETAIL_SIZE,
                        crate::ui::style::DEFAULT_FONT_WEIGHT,
                    ),
                );
                label_height + (label.ascent - label.descent) - (shortcut.ascent - shortcut.descent)
            };
        let secondary_height = self
            .secondary_action
            .as_ref()
            .map(|(label, shortcut)| {
                shortcut_height(label, crate::ui::style::DEFAULT_FONT_WEIGHT, shortcut)
            })
            .unwrap_or(label_height);
        let shortcut_height = self.shortcut.as_ref().map_or(secondary_height, |shortcut| {
            shortcut_height(&self.title, title_weight, shortcut)
        });

        let box_div = div()
            .max_w(tooltip_width)
            .when(
                self.file_info.is_some()
                    || self.wrap_title
                    || self.meta.is_some()
                    || self.secondary_action.is_some(),
                |tooltip| tooltip.w(tooltip_width),
            )
            .border(rems(0.0625))
            .border_color(gpui::transparent_black())
            .when(self.preview_view.is_none(), |this| {
                this.bg(theme.menu_surface)
                    .border_color(theme.menu_border)
                    .rounded(rems(0.5))
                    .shadow(tooltip_shadow())
            })
            .font_family("Inter")
            .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
            .line_height(relative(1.25))
            .py_2()
            .px_3()
            .flex()
            .flex_col()
            .gap(rems(0.25))
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .min_w_0()
                    .text_color(if self.file_info.is_some() {
                        theme.accent
                    } else {
                        theme.text
                    })
                    .text_size(TITLE_SIZE)
                    .font_weight(title_weight)
                    .flex()
                    .items_start()
                    .gap(shortcut_gap)
                    .child(div().flex_1().min_w_0().flex().flex_col().children(
                        title_lines.into_iter().map(|line| {
                            div()
                                .when(self.file_info.is_some() || self.meta.is_none(), |title| {
                                    title.whitespace_nowrap()
                                })
                                .when(self.meta.is_some() && self.shortcut.is_some(), |title| {
                                    title.truncate()
                                })
                                .child(line)
                        }),
                    ))
                    .when_some(self.shortcut.clone(), |row, shortcut| {
                        row.child(
                            div()
                                .h(label_height)
                                .line_height(shortcut_height)
                                .whitespace_nowrap()
                                .text_color(theme.text_muted)
                                .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
                                .text_size(DETAIL_SIZE)
                                .child(shortcut),
                        )
                    }),
            )
            .when_some(
                self.secondary_action.clone(),
                |tooltip, (label, shortcut)| {
                    tooltip.child(
                        div()
                            .flex_none()
                            .w_full()
                            .flex()
                            .items_start()
                            .gap(rems(0.75))
                            .text_size(TITLE_SIZE)
                            .text_color(theme.text)
                            .child(div().flex_1().whitespace_nowrap().child(label))
                            .child(
                                div()
                                    .h(label_height)
                                    .line_height(secondary_height)
                                    .whitespace_nowrap()
                                    .text_size(DETAIL_SIZE)
                                    .text_color(theme.text_muted)
                                    .child(shortcut),
                            ),
                    )
                },
            )
            .when_some(self.meta.clone(), |this, meta| {
                this.child(
                    div()
                        .flex_none()
                        .max_w((tooltip_width - chrome).max(px(1.0)))
                        .text_color(theme.text_muted)
                        .text_size(DETAIL_SIZE)
                        .map(|block| match meta_lines {
                            Some(lines) => block.flex().flex_col().children(
                                lines
                                    .into_iter()
                                    .map(|line| div().whitespace_nowrap().child(line)),
                            ),
                            None => block.child(meta),
                        }),
                )
            })
            .when(self.file_info.is_some(), |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .text_size(DETAIL_SIZE)
                        .text_color(theme.text_muted)
                        .children(
                            body_lines
                                .into_iter()
                                .map(|line| div().whitespace_nowrap().child(line)),
                        ),
                )
            })
            .when(!notice_lines.is_empty(), |this| {
                this.child(
                    div()
                        .flex_none()
                        .w_full()
                        .flex()
                        .flex_col()
                        .px(rems(0.375))
                        .py(rems(0.375))
                        .border(rems(0.0625))
                        .border_color(theme.accent.opacity(0.6))
                        .rounded(rems(0.25))
                        .bg(theme.accent.opacity(0.06))
                        .text_size(DETAIL_SIZE)
                        .text_color(theme.accent)
                        .children(
                            notice_lines
                                .into_iter()
                                .map(|line| div().whitespace_nowrap().child(line)),
                        ),
                )
            });

        if self.native_presentation {
            if let Some(preview) = self.preview_view.clone() {
                let limit = size(
                    (tooltip_width - chrome).max(px(1.0)),
                    rem_pixels(rems(24.0)),
                );
                preview.update(cx, |preview, _| preview.maximum_size = Some(limit));
                return frame(theme)
                    .w(tooltip_width)
                    .flex()
                    .flex_col()
                    .font_family("Inter")
                    .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
                    .child(
                        div()
                            .px_3()
                            .pt_2()
                            .max_h(limit.height)
                            .overflow_hidden()
                            .child(preview),
                    )
                    .child(box_div)
                    .into_any_element();
            }
        }

        // Décalage pour éviter que le tooltip n'apparaisse exactement sous le pointeur de la souris
        if let Some(preview) = self.preview_view.clone() {
            PreviewTooltip::new(box_div.into_any_element(), preview).into_any_element()
        } else {
            if let Some(bounds) = self.fixed_bounds.clone() {
                CursorTooltip::anchored(box_div.into_any_element(), bounds).into_any_element()
            } else {
                CursorTooltip::new(box_div.into_any_element()).into_any_element()
            }
        }
    }
}

/// Type, size, permissions and modification date lines, measured before layout so they never wrap.
fn file_detail_lines(info: &super::FileInfo, cx: &App) -> Vec<SharedString> {
    let i18n = cx.i18n();
    let mut args = FluentArgs::new();
    args.set("value", info.type_label.clone());
    let type_line = i18n.text_with_args(Message::TooltipType, &args);
    args.set(
        "value",
        format_size(info.size.0, info.size.1, info.size.2, i18n.language()),
    );
    let size_line = i18n.text_with_args(Message::TooltipSize, &args);
    let mut lines = vec![type_line, size_line];
    if let Some(mode) = info.mode {
        args.set("value", crate::ui::format::permissions::paired(mode));
        lines.push(i18n.text_with_args(Message::TooltipPermissions, &args));
    }
    args.set(
        "value",
        format_date(info.date, crate::ui::format::date_format(cx)),
    );
    lines.push(i18n.text_with_args(Message::TooltipModified, &args));
    lines
}

fn network_tooltip_lines(
    file: &oxyde_platform_api::models::FileEntry,
    i18n: &crate::ui::i18n::I18n,
) -> Vec<SharedString> {
    let details = file.network_details.as_ref();
    let category = crate::ui::components::file_list::network_category(file, i18n);
    [
        (Message::TooltipNetworkCategory, category),
        (
            Message::TooltipNetworkWorkgroup,
            details.map(|d| d.workgroup.clone()).unwrap_or_default(),
        ),
        (
            Message::TooltipNetworkLocation,
            details.map(|d| d.location.clone()).unwrap_or_default(),
        ),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .map(|(message, value)| {
        let mut args = FluentArgs::new();
        args.set("value", value);
        i18n.text_with_args(message, &args)
    })
    .collect()
}

// Keep tooltip shadows softer without changing shadows on menus or dialogs.
#[cfg(target_os = "windows")]
pub(super) fn tooltip_shadow() -> Vec<BoxShadow> {
    let mut shadows = crate::ui::style::rem_shadow(true);
    for shadow in &mut shadows {
        shadow.color = shadow.color.opacity(0.5);
    }
    shadows
}

// Hover surfaces float over other windows on a Linux desktop: same shadow as the menus.
#[cfg(not(target_os = "windows"))]
pub(super) fn tooltip_shadow() -> Vec<BoxShadow> {
    crate::ui::style::rem_shadow(true)
}
