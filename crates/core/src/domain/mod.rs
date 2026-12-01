#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod error;
pub mod framing;
pub mod value_objects;
pub mod workflow;

pub use error::DomainError;
pub use framing::{compute_montage_duration_sec, compute_safe_zone, SafeZoneGeometry};
pub use value_objects::{
    ClipRange, FrameBuffer, FrameSequence, PanOffset, PlaybackPosition, VideoDimensions,
    YouTubeTitle,
};
pub use workflow::{ClipBuilderMode, Draft, RenderRequest, ScheduleJobRequest, Validated};
