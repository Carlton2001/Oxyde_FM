//! Thumbnail budgets shared by the cache and confined readers.
pub const THUMB_SIZE: u32 = 256;
#[derive(Clone, Copy)]
pub struct ThumbnailDecodeLimits {
    pub encoded_bytes: u64,
    pub side: u32,
    pub alloc_bytes: u64,
}

// Cache entries are our small, generated thumbnails, not full source images.
pub const CACHE_DECODE_LIMITS: ThumbnailDecodeLimits = ThumbnailDecodeLimits {
    encoded_bytes: 4 * 1024 * 1024,
    side: 1024,
    alloc_bytes: 8 * 1024 * 1024,
};
pub const SOURCE_DECODE_LIMITS: ThumbnailDecodeLimits = ThumbnailDecodeLimits {
    encoded_bytes: 64 * 1024 * 1024,
    side: 32768,
    alloc_bytes: 128 * 1024 * 1024,
};
