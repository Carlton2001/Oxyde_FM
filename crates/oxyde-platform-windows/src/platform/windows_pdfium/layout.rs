//! Pixel sizes of rendered pages and the page list sent before the first page.
use crate::models::CommandError;

/// Page sizes are listed once; a larger document still lists its first pages.
pub(in crate::platform) const MAX_LISTED_PAGES: u32 = 100_000;
/// Time spent measuring pages before the first reply; the session allows 15 s in all.
pub(in crate::platform) const SIZE_BUDGET: std::time::Duration = std::time::Duration::from_secs(3);

#[derive(Debug, PartialEq, Eq)]
pub(in crate::platform) struct PixelLayout {
    pub width: u32,
    pub height: u32,
    pub byte_len: usize,
}

impl PixelLayout {
    pub(in crate::platform) fn bounded(
        width: u32,
        height: u32,
        max_side: u32,
    ) -> Result<Self, CommandError> {
        if width == 0 || height == 0 || width > max_side || height > max_side {
            return Err(CommandError::Other(format!(
                "Invalid PDF preview dimensions {width}x{height} (maximum {max_side} per side)"
            )));
        }
        let byte_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| CommandError::Other("PDF preview buffer size overflow".into()))?;
        Ok(Self {
            width,
            height,
            byte_len,
        })
    }

    pub(in crate::platform) fn fit_within(
        width: f32,
        height: f32,
        max_side: u32,
    ) -> Result<Self, CommandError> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(CommandError::Other("Invalid PDF page size".into()));
        }
        // Normalize in f64 to avoid overflowing a scale factor for tiny valid sizes.
        // One pixel is the minimum representable side for an extremely thin page.
        let longest = f64::from(width.max(height));
        let fit = |side: f32| {
            (f64::from(side) / longest * f64::from(max_side))
                .round()
                .clamp(1.0, f64::from(max_side)) as u32
        };
        Self::bounded(fit(width), fit(height), max_side)
    }
}

/// One `width height` line per page. Pages past the budget are listed as `0 0`:
/// thousands of pages on a slow disk would otherwise outlast the session deadline.
/// The parent gives them the size of the last measured page, and each page still
/// renders at its real size. So is a page that cannot be read: it fails alone when shown,
/// and the document is refused only when none of its pages can be.
pub(in crate::platform) fn list_sizes(
    count: u32,
    budget: std::time::Duration,
    mut measure: impl FnMut(u32) -> Result<(f32, f32), CommandError>,
) -> Result<String, CommandError> {
    if count == 0 {
        return Err(CommandError::Other("Empty PDF".into()));
    }
    let started = std::time::Instant::now();
    let mut sizes = String::new();
    let mut refusal = None;
    let mut measured = false;
    for index in 0..count {
        if index > 0 && started.elapsed() >= budget {
            sizes.push_str("0 0\n");
            continue;
        }
        match measure(index) {
            Ok((width, height)) => {
                measured = true;
                sizes.push_str(&format!("{width} {height}\n"));
            }
            Err(error) => {
                refusal.get_or_insert(error);
                sizes.push_str("0 0\n");
            }
        }
    }
    match refusal {
        Some(error) if !measured => Err(error),
        _ => Ok(sizes),
    }
}

#[cfg(test)]
#[path = "tests/layout.rs"]
mod tests;
