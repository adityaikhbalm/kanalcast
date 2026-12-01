pub use kanalcast_core::domain::DomainError;
use thiserror::Error;

/// Strongly-typed UI/application boundary errors delegating core domain invariants to `kanalcast_core`.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AppBoundaryError {
    #[error(transparent)]
    Domain(#[from] DomainError),

    #[error("No active video project loaded yet")]
    NoActiveProject,

    #[error("Failed to import project: {0}")]
    ImportFailed(String),

    #[error("Failed to render 9:16 vertical clip: {0}")]
    RenderFailed(String),

    #[error("Media decoder error: {0}")]
    MediaPipeline(String),

    #[error("Failed to save configuration: {0}")]
    ConfigSaveFailed(String),
}
