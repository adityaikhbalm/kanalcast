pub mod error;
pub mod framing;
pub mod value_objects;
pub mod workflow;

pub use error::DomainError;
pub use framing::{SafeZoneGeometry, compute_montage_duration_sec, compute_safe_zone};
pub use value_objects::{
    ClipRange, FrameBuffer, FrameSequence, PanOffset, PlaybackPosition, VideoDimensions,
};
pub use workflow::{
    ClipBuilderMode, Draft, Locale, NavTab, OperationFeedback, PlatformTarget, PlaybackStatus,
    RenderJob, SettingsSubTab, StudioToolTab, ThemeMode, Validated,
};
