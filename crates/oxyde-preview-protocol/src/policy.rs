use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Policy {
    pub encoded_bytes: usize,
    pub svg_bytes: usize,
    pub source_side: u32,
    pub source_bytes: u64,
    pub output_side: u32,
    pub frame_bytes: usize,
    pub frame_count: usize,
    pub animation_time: Duration,
}

/// Hover previews and grid thumbnails. Sources up to 256 MiB of pixels (about 67
/// megapixels) decode, as in the Viewer: 128 MiB refused 8K wallpapers.
pub const POLICY: Policy = Policy {
    encoded_bytes: 64 * 1024 * 1024,
    svg_bytes: 2 * 1024 * 1024,
    source_side: 32768,
    source_bytes: 256 * 1024 * 1024,
    output_side: 1024,
    frame_bytes: 32 * 1024 * 1024,
    frame_count: 256,
    animation_time: Duration::from_secs(2),
};

/// One frame, sharp enough for the columns of the gallery.
pub const GALLERY_POLICY: Policy = Policy {
    output_side: 512,
    frame_count: 1,
    ..POLICY
};

/// Viewer images keep their source resolution up to the usual GPU texture side
/// (16384) and 256 MiB of pixels (about 67 megapixels). Larger sources are
/// reduced to fit; animations beyond 256 MiB of frames become static.
pub const VIEWER_POLICY: Policy = Policy {
    encoded_bytes: 128 * 1024 * 1024,
    svg_bytes: 16 * 1024 * 1024,
    source_side: 65535,
    source_bytes: 256 * 1024 * 1024,
    output_side: 16384,
    frame_bytes: 256 * 1024 * 1024,
    frame_count: 1024,
    animation_time: Duration::from_secs(10),
};
/// Vector sources are rasterized at most this wide, whatever the policy.
pub const MAX_SVG_SIDE: u32 = 4096;

/// Largest intrinsic side carried to the display; the raster is bounded separately.
pub const MAX_NATURAL_SIDE: u32 = 32768;
