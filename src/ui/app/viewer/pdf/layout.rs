//! A PDF page's text laid out for selection: its characters, their boxes as
//! fractions of the page, the lines they form, and where a pointer falls among them.
use oxyde_lib::platform::PdfPageText;
use std::ops::Range;

/// Vertical distance, as a fraction of the page's height, within which lines compete
/// for a point by their horizontal distance: about two lines of body text.
const LINE_TOLERANCE: f32 = 0.03;

/// Horizontal distance, as a fraction of the page's width, within which lines
/// start at the same left edge and so share a column.
const ALIGN_TOLERANCE: f32 = 0.01;

pub(in crate::ui::app::viewer) struct PageText {
    text: String,
    /// Byte offset of each character, then the text's length.
    starts: Vec<u32>,
    boxes: Vec<[f32; 4]>,
    lines: Vec<Line>,
}

struct Line {
    /// Its characters, without the line break that ends it.
    chars: Range<usize>,
    bounds: [f32; 4],
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

fn center(side: &[f32; 4]) -> f32 {
    (side[0] + side[2]) / 2.0
}

impl From<PdfPageText> for PageText {
    fn from(page: PdfPageText) -> Self {
        let (mut text, mut boxes) = (page.text, page.boxes);
        // The worker sends as many characters as boxes; anything else is cut to match.
        let mut starts: Vec<u32> = text
            .char_indices()
            .map(|(index, _)| index as u32)
            .take(boxes.len())
            .collect();
        if let Some((cut, _)) = text.char_indices().nth(starts.len()) {
            text.truncate(cut);
        }
        boxes.truncate(starts.len());
        starts.push(text.len() as u32);
        let mut lines = Vec::new();
        let mut first = 0;
        for (index, c) in text.chars().enumerate() {
            if c == '\n' {
                lines.push(first..index);
                first = index + 1;
            }
        }
        lines.push(first..boxes.len());
        let lines = lines
            .into_iter()
            .filter_map(|chars| {
                let bounds = boxes[chars.clone()].iter().copied().reduce(union)?;
                Some(Line { chars, bounds })
            })
            .collect();
        Self {
            text,
            starts,
            boxes,
            lines,
        }
    }
}

impl PageText {
    pub(in crate::ui::app::viewer) fn len(&self) -> usize {
        self.boxes.len()
    }

    fn byte(&self, index: usize) -> usize {
        self.starts[index.min(self.len())] as usize
    }

    fn char_at_byte(&self, byte: usize) -> usize {
        self.starts
            .partition_point(|start| (*start as usize) < byte)
    }

    /// The text of characters `range`, clamped to the page.
    pub(in crate::ui::app::viewer) fn slice(&self, range: Range<usize>) -> &str {
        &self.text[self.byte(range.start)..self.byte(range.end).max(self.byte(range.start))]
    }

    /// The caret position nearest to a point given as fractions of the page, whose
    /// width is `ratio` times its height.
    pub(in crate::ui::app::viewer) fn position_at(&self, x: f32, y: f32, ratio: f32) -> usize {
        let dy = |line: &Line| (line.bounds[1] - y).max(y - line.bounds[3]).max(0.0);
        let Some(nearest) = self.lines.iter().map(dy).min_by(f32::total_cmp) else {
            return 0;
        };
        let candidates: Vec<&Line> = self
            .lines
            .iter()
            .filter(|line| dy(line) <= nearest + LINE_TOLERANCE)
            .collect();
        // A short line's column reaches as far right as the lines starting with it:
        // a point past its end stays beside it rather than going to a longer line.
        let dx = |line: &Line| {
            let right = candidates
                .iter()
                .filter(|other| (other.bounds[0] - line.bounds[0]).abs() <= ALIGN_TOLERANCE)
                .fold(line.bounds[2], |right, other| right.max(other.bounds[2]));
            (line.bounds[0] - x).max(x - right).max(0.0) * ratio
        };
        // Among the lines about as close vertically, the one beside the point: a
        // paragraph gap stays in its column, and the bottom margin reaches the last line.
        let Some(line) = candidates
            .iter()
            .min_by(|a, b| dx(a).total_cmp(&dx(b)).then(dy(a).total_cmp(&dy(b))))
        else {
            return 0;
        };
        let across = |index: &usize| {
            let side = &self.boxes[*index];
            (side[0] - x).max(x - side[2]).max(0.0)
        };
        let Some(nearest) = line
            .chars
            .clone()
            .min_by(|a, b| across(a).total_cmp(&across(b)))
        else {
            return line.chars.start;
        };
        // Right-to-left runs place the next character to the left.
        let here = center(&self.boxes[nearest]);
        let next = (nearest + 1 < line.chars.end).then(|| center(&self.boxes[nearest + 1]));
        let previous = (nearest > line.chars.start).then(|| center(&self.boxes[nearest - 1]));
        let backwards = next.map_or_else(
            || previous.is_some_and(|left| left > here),
            |right| right < here,
        );
        if (x > here) != backwards {
            nearest + 1
        } else {
            nearest
        }
    }

    /// The box of each line, as fractions of the page.
    pub(in crate::ui::app::viewer) fn line_bounds(&self) -> impl Iterator<Item = [f32; 4]> + '_ {
        self.lines.iter().map(|line| line.bounds)
    }

    /// Whether a point, as fractions of the page, lies on a line of text.
    pub(in crate::ui::app::viewer) fn on_line(&self, x: f32, y: f32) -> bool {
        self.lines.iter().any(|line| {
            let side = line.bounds;
            (side[0]..=side[2]).contains(&x) && (side[1]..=side[3]).contains(&y)
        })
    }

    /// The word around character `index` (letters, digits and `_`), else that character.
    pub(in crate::ui::app::viewer) fn word_at(&self, index: usize) -> Range<usize> {
        let bytes = crate::ui::app::viewer::text::word_at(&self.text, self.byte(index));
        self.char_at_byte(bytes.start)..self.char_at_byte(bytes.end)
    }

    /// The characters of the line holding character `index`, without its break.
    pub(in crate::ui::app::viewer) fn line_at(&self, index: usize) -> Range<usize> {
        let index = index.min(self.len());
        let start = self.text[..self.byte(index)]
            .rfind('\n')
            .map_or(0, |byte| self.char_at_byte(byte) + 1);
        let end = self.text[self.byte(index)..]
            .find('\n')
            .map_or(self.len(), |byte| {
                self.char_at_byte(self.byte(index) + byte)
            });
        start..end
    }

    /// One box per line crossed by characters `range`, around its selected part.
    pub(in crate::ui::app::viewer) fn highlights(&self, range: Range<usize>) -> Vec<[f32; 4]> {
        self.lines
            .iter()
            .filter_map(|line| {
                let from = line.chars.start.max(range.start);
                let to = line.chars.end.min(range.end);
                let selected = self.boxes.get(from..to)?.iter().copied().reduce(union)?;
                // As tall as the line, so a selection reads as one band.
                Some([selected[0], line.bounds[1], selected[2], line.bounds[3]])
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/layout.rs"]
mod tests;
