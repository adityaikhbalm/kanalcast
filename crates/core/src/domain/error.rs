use crate::error::KanalCastError;
use thiserror::Error;

/// Strict domain invariant errors shared across all KanalCast frontends and services.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DomainError {
    #[error("Crop pan offset must be a finite number")]
    NonFinitePanOffset,

    #[error("Video dimensions {width}x{height} must be positive and even")]
    InvalidDimensions { width: u32, height: u32 },

    #[error("Clip range must be non-negative with end > start (got {start_ms}ms..{end_ms}ms)")]
    InvalidClipRange { start_ms: u64, end_ms: u64 },

    #[error("RGBA frame byte length mismatch: expected {expected}, got {actual}")]
    InvalidRgbaBuffer { expected: usize, actual: usize },

    #[error("Source video path cannot be empty")]
    EmptyVideoPath,

    #[error("Montage requires at least {required} segments (got {actual})")]
    InsufficientMontageSegments { required: usize, actual: usize },

    #[error("Title cannot be empty")]
    EmptyTitle,

    #[error("Title exceeds {max} characters (got {len})")]
    TitleTooLong { len: usize, max: usize },

    #[error("Timezone '{timezone}' is empty or unrecognized")]
    InvalidTimezone { timezone: String },

    #[error("Schedule payload requires a non-empty title or caption")]
    EmptyScheduleCaption,

    #[error("Invalid schedule timestamp: {reason}")]
    InvalidScheduleTime { reason: String },
}

impl From<DomainError> for KanalCastError {
    fn from(err: DomainError) -> Self {
        Self::Validation(err.to_string())
    }
}
