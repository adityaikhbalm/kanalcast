use thiserror::Error;

pub type Result<T> = std::result::Result<T, KanalCastError>;

#[derive(Debug, Error)]
pub enum KanalCastError {
    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Authentication required or expired for {platform}: {message}")]
    Auth { platform: String, message: String },

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Media processing error: {0}")]
    Media(String),

    #[error("Platform API error ({platform}): {message}")]
    PlatformApi { platform: String, message: String },

    #[error("Storage error: {0}")]
    Storage(String),

    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("HTTP error: {0}")]
    Http(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Encryption error: {0}")]
    Crypto(String),
}

impl From<reqwest::Error> for KanalCastError {
    fn from(err: reqwest::Error) -> Self {
        Self::Http(crate::http::format_reqwest_error(&err))
    }
}
