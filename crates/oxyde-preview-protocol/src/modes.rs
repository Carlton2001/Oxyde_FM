pub const PREVIEW_FLAG: &str = "--oxyde-preview-worker-v1";

pub mod image {
    pub const IMAGE_KIND: u8 = 0;
    pub const THUMBNAIL_KIND: u8 = 1;
    pub const VIEWER_KIND: u8 = 2;
    pub const AUDIO_KIND: u8 = 3;
    pub const AUDIO_THUMBNAIL_KIND: u8 = 4;

    pub const FLAG: &str = "--oxyde-image-handle-worker-v1";
    pub const THUMBNAIL_FLAG: &str = "--oxyde-thumbnail-handle-worker-v1";
    /// Full-resolution Viewer image in its own, larger resource job.
    pub const VIEWER_FLAG: &str = "--oxyde-viewer-image-handle-worker-v1";
    pub const SESSION_FLAG: &str = "--oxyde-image-session-worker-v1";
    pub const SESSION_REQUESTS: u64 = 32;
    /// Thumbnails go through whole folders, at a few tens of milliseconds each.
    pub const THUMBNAIL_REQUESTS: u64 = 240;
    /// The descriptive fields of a file, for batch renaming: short texts, no pixels.
    pub const FIELDS_KIND: u8 = 5;
    /// A batch reads hundreds of files: starting a process for every 32 would take most of
    /// the time. Their requests still fit in the pipe together (17 bytes each, 4 KiB).
    pub const FIELDS_REQUESTS: u64 = 240;
    /// A thumbnail for a card of the gallery, as wide as its column.
    pub const GALLERY_KIND: u8 = 6;
}

pub mod audio {
    pub const FLAG: &str = "--oxyde-audio-metadata-handle-worker-v1";
}

pub mod office {
    pub const FLAG: &str = "--oxyde-office-text-handle-worker-v1";
    pub const SEARCH_FLAG: &str = "--oxyde-office-search-handle-worker-v1";
}

pub mod icon {
    pub const FLAG: &str = "--oxyde-icon-session-worker-v1";
    pub const MAX_INPUT: usize = 4095; // At most the capacity of the parent's stdin pipe, minus its gate.
    pub const MAX_REPLY: usize = 1024 * 1024;
    pub const MAX_REQUESTS: u64 = 64;
}
