//! Text and icons painted in places already known, for what a list shows many of: anything
//! left to the layout engine is laid out again at each frame of a scroll. Lengths are
//! rounded as the layout engine rounds them, so both draw the same picture.
use gpui::*;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// Each font is the run of a whole line, whose length and color change with the line.
struct Fonts {
    prose: RefCell<TextRun>,
    tabular: RefCell<TextRun>,
    line_height: DefiniteLength,
}

/// The fonts the items of a list share, read from the window by the first one drawn.
#[derive(Clone, Default)]
pub(crate) struct ListFonts(Rc<OnceCell<Fonts>>);

impl ListFonts {
    fn get(&self, window: &Window) -> &Fonts {
        self.0.get_or_init(|| {
            let style = window.text_style();
            let run = |features: FontFeatures| {
                RefCell::new(TextRun {
                    len: 0,
                    font: Font {
                        features,
                        ..style.font()
                    },
                    color: style.color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                })
            };
            Fonts {
                prose: run(style.font_features.clone()),
                tabular: run(crate::style::TNUM.clone()),
                line_height: style.line_height,
            }
        })
    }
}

/// One line of text, cut by an ellipsis where it does not fit.
pub(crate) struct Line {
    text: SharedString,
    size: Rems,
    color: Hsla,
    height: Option<Rems>,
    tabular: bool,
    align: TextAlign,
    cut: TruncateFrom,
}

impl Line {
    pub(crate) fn new(text: impl Into<SharedString>, size: Rems, color: Hsla) -> Self {
        Self {
            text: text.into(),
            size,
            color,
            height: None,
            tabular: false,
            align: TextAlign::Left,
            cut: TruncateFrom::End,
        }
    }

    /// The height of the line, else the font's own.
    pub(crate) fn height(mut self, height: Rems) -> Self {
        self.height = Some(height);
        self
    }

    /// Tabular figures (`crate::style::TabularFigures`).
    pub(crate) fn tabular(mut self) -> Self {
        self.tabular = true;
        self
    }

    pub(crate) fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Cut in its middle, where its end tells it from others.
    pub(crate) fn cut_middle(mut self) -> Self {
        self.cut = TruncateFrom::Middle;
        self
    }
}

struct Placed {
    crop: Bounds<Pixels>,
    bounds: Bounds<Pixels>,
    part: Part,
}

enum Part {
    Icon(&'static str, Hsla),
    Disc(Hsla),
    Text(Arc<LineLayout>, Hsla),
}

/// Takes the parts of a picture, each with its place in the window.
pub(crate) struct Painting<'a> {
    fonts: &'a ListFonts,
    crop: Bounds<Pixels>,
    placed: Vec<Placed>,
    window: &'a mut Window,
    cx: &'a mut App,
}

/// An element as large as its parent, whose parts `place` puts within its bounds.
pub(crate) fn painted(
    fonts: ListFonts,
    place: impl FnOnce(Bounds<Pixels>, &mut Painting) + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let mut painting = Painting {
                fonts: &fonts,
                crop: bounds,
                placed: Vec::with_capacity(12),
                window,
                cx,
            };
            place(bounds, &mut painting);
            painting.placed
        },
        // One layer for all: finding what lies under each part would cost more than the
        // parts. A layer draws discs, then icons, then text, whatever their order here.
        |_, placed, window, cx| {
            window.paint_layer(|window| {
                for part in placed {
                    part.paint(window, cx);
                }
            })
        },
    )
    .absolute()
    .inset_0()
}

impl Painting<'_> {
    pub(crate) fn rems(&self, length: Rems) -> Pixels {
        self.snapped(length.to_pixels(self.window.rem_size()))
    }

    pub(crate) fn snapped(&self, length: Pixels) -> Pixels {
        self.window.pixel_snap(length)
    }

    /// Where what is `size` long starts, in the middle of `room` from `start`.
    pub(crate) fn centered(&self, start: Pixels, room: Pixels, size: Pixels) -> Pixels {
        let scale = self.window.scale_factor();
        start + px(half_rest(room.as_f32() * scale, size.as_f32() * scale) / scale)
    }

    /// A square of `side` at `left`, in the middle of the height of `area`.
    pub(crate) fn square(
        &self,
        area: Bounds<Pixels>,
        left: Pixels,
        side: Pixels,
    ) -> Bounds<Pixels> {
        let top = self.centered(area.top(), area.size.height, side);
        Bounds::new(point(left, top), size(side, side))
    }

    /// Crops what is placed next.
    pub(crate) fn crop(&mut self, crop: Bounds<Pixels>) {
        self.crop = crop;
    }

    fn place(&mut self, bounds: Bounds<Pixels>, part: Part) {
        self.placed.push(Placed {
            crop: self.crop,
            bounds,
            part,
        });
    }

    pub(crate) fn icon(&mut self, path: &'static str, bounds: Bounds<Pixels>, color: Hsla) {
        self.place(bounds, Part::Icon(path, color));
    }

    pub(crate) fn disc(&mut self, bounds: Bounds<Pixels>, color: Hsla) {
        self.place(bounds, Part::Disc(color));
    }

    /// Puts a line in the middle of the height of `area`, cut to its width, and returns
    /// the place the layout engine would give the text, from the left of `area`.
    pub(crate) fn text(&mut self, line: Line, area: Bounds<Pixels>) -> Bounds<Pixels> {
        let fonts = self.fonts.get(self.window);
        let (rem_size, scale) = (self.window.rem_size(), self.window.scale_factor());
        let font_size = line.size.to_pixels(rem_size);
        let height = self.window.pixel_snap(match line.height {
            Some(height) => height.to_pixels(rem_size),
            None => fonts.line_height.to_pixels(font_size.into(), rem_size),
        });
        let room = area.size.width.max(px(0.0));
        // Linux allows line breaks in names, and a shaped line holds none.
        let text = if line.text.contains('\n') {
            line.text.replace('\n', " ").into()
        } else {
            line.text
        };
        let mut run = if line.tabular {
            fonts.tabular.borrow_mut()
        } else {
            fonts.prose.borrow_mut()
        };
        run.len = text.len();
        run.color = line.color;
        let runs = std::slice::from_ref(&*run);
        let system = self.window.text_system();
        let whole = system.layout_line(&text, font_size, runs, None);
        let width = px((whole.width.ceil().as_f32() * scale).ceil() / scale).min(room);
        let shaped = if whole.width <= room {
            whole
        } else {
            let (text, runs) = self
                .cx
                .text_system()
                .line_wrapper(run.font.clone(), font_size)
                .truncate_line(text, room, "…", runs, line.cut);
            system.layout_line(&text, font_size, &runs, None)
        };
        let left = area.left()
            + match line.align {
                TextAlign::Left => px(0.0),
                TextAlign::Center => (room - shaped.width) / 2.0,
                TextAlign::Right => room - shaped.width,
            };
        let top = self.centered(area.top(), area.size.height, height);
        self.place(
            Bounds::new(point(left, top), size(shaped.width, height)),
            Part::Text(shaped, line.color),
        );
        Bounds::new(point(area.left(), top), size(width, height))
    }
}

/// Half of what `size` leaves of `room`, in device pixels, rounded as the layout engine does.
fn half_rest(room: f32, size: f32) -> f32 {
    let half = (room.round() - size.round()) / 2.0;
    (half.abs() - 0.5).ceil().copysign(half)
}

/// Paints a line as GPUI does, without the layer it gives to each.
fn paint_line(line: &LineLayout, bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let baseline = (bounds.size.height - line.ascent - line.descent) / 2.0 + line.ascent;
    let origin = bounds.origin + point(px(0.0), baseline);
    for run in &line.runs {
        for glyph in &run.glyphs {
            let origin = origin + glyph.position;
            let _ = if glyph.is_emoji {
                window.paint_emoji(origin, run.font_id, glyph.id, line.font_size)
            } else {
                window.paint_glyph(origin, run.font_id, glyph.id, line.font_size, color)
            };
        }
    }
}

impl Placed {
    fn paint(self, window: &mut Window, cx: &mut App) {
        let Self { crop, bounds, part } = self;
        window.with_content_mask(Some(ContentMask { bounds: crop }), |window| match part {
            // Fails only for an icon missing from the program or a glyph from the fonts,
            // which then stays blank.
            Part::Icon(path, color) => {
                let still = TransformationMatrix::unit();
                let _ = window.paint_svg(bounds, path.into(), None, still, color, cx);
            }
            Part::Text(line, color) => paint_line(&line, bounds, color, window),
            Part::Disc(color) => {
                window.paint_quad(fill(bounds, color).corner_radii(bounds.size.height / 2.0));
            }
        });
    }
}

#[cfg(test)]
#[path = "painted/tests/rounding.rs"]
mod tests;
