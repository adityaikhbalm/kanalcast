#![deny(clippy::all)]

pub mod analytics;
pub mod application;
pub mod captions;
pub mod config;
pub mod db;
pub mod domain;
pub mod error;
pub mod ffmpeg_setup;
pub mod http;
pub mod media;
pub mod models;
pub mod path_safety;
pub mod platforms;
pub mod ports;
pub mod preflight;
pub mod process_guard;
pub mod scheduler;
pub mod seo;
pub mod storage;
pub mod storage_stats;
pub mod tracker;
pub mod trends;
pub mod vision;
pub mod whisper;

pub use application::{CoreServices, LocalCorePorts, SystemTelemetry};
pub use config::{AppConfig, SecretKey, SecretStore};
pub use db::Database;
pub use error::{KanalCastError, Result};
pub use models::*;
