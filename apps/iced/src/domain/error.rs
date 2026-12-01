use thiserror::Error;

/// Strongly-typed domain and boundary errors decoupled from UI widgets and SQLite/HTTP drivers.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    #[error("Video dimensions {width}x{height} must be positive and even")]
    InvalidDimensions { width: u32, height: u32 },

    #[error("RGBA frame byte length mismatch: expected {expected} bytes, got {actual}")]
    InvalidRgbaBuffer { expected: usize, actual: usize },

    #[error("Clip range {start_ms}ms..{end_ms}ms is invalid (start must be non-negative and less than end)")]
    InvalidClipRange { start_ms: u64, end_ms: u64 },

    #[error("Horizontal crop pan offset must be a finite number")]
    NonFinitePanOffset,

    #[error("Source video path cannot be empty")]
    EmptyVideoPath,

    #[error("Montage mode requires at least {required} segments, found {actual}")]
    InsufficientMontageSegments { required: usize, actual: usize },

    #[error("No active video project loaded yet")]
    NoActiveProject,

    #[error("Failed to import project: {0}")]
    ImportFailed(String),

    #[error("Failed to render 9:16 vertical clip: {0}")]
    RenderFailed(String),

    #[error("Media decoder error: {0}")]
    MediaPipeline(String),
}
