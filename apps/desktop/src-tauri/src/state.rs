use chrono::{DateTime, Utc};
use kanalcast_core::application::{CoreServices, LocalCorePorts, SystemTelemetry};
use kanalcast_core::config::AppConfig;
use kanalcast_core::db::Database;
use kanalcast_core::models::{PlatformCredentialStatus, WhisperStatus};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};

pub struct DbState(pub Arc<Database>);

pub struct ServicesState(pub Arc<CoreServices<LocalCorePorts>>);

pub struct RenderCancelState(pub Mutex<Option<Arc<AtomicBool>>>);

pub struct AutoQcCancelState(pub Mutex<Option<Arc<AtomicBool>>>);

pub struct OAuthCancelState(pub Mutex<Option<tokio::sync::oneshot::Sender<()>>>);

pub struct BgQueueAbortState(pub Mutex<Option<tauri::async_runtime::JoinHandle<()>>>);

pub struct BlurThrottleGenState(pub Arc<AtomicU64>);

#[derive(Debug, Clone)]
pub struct ManualOAuthPending {
    pub provider: String,
    pub redirect_uri: String,
    pub state: String,
    pub verifier: Option<String>,
    pub expires_at: DateTime<Utc>,
}

pub struct ManualOAuthState(pub Mutex<Option<ManualOAuthPending>>);

#[derive(Debug, Serialize)]
pub struct MetaDiscoveryResponse {
    pub page_id: Option<String>,
    pub page_name: Option<String>,
    pub ig_user_id: Option<String>,
    pub ig_username: Option<String>,
    pub pages_found: usize,
    pub diagnostic: Option<String>,
    pub config: AppConfig,
    pub credentials: Vec<PlatformCredentialStatus>,
}

#[derive(Debug, Serialize)]
pub struct OAuthManualStart {
    pub provider: String,
    pub auth_url: String,
    pub state: String,
    pub verifier: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OAuthCompleteResult {
    pub provider: String,
    pub message: String,
    pub config: AppConfig,
    pub credentials: Vec<PlatformCredentialStatus>,
}

#[derive(Debug, Serialize)]
pub struct SystemStatus {
    pub version: String,
    pub ffmpeg_version: Option<String>,
    pub ffmpeg_error: Option<String>,
    pub config: AppConfig,
    pub credentials: Vec<PlatformCredentialStatus>,
    pub whisper_status: WhisperStatus,
    /// Names of secrets currently saved in Keyring/env (values are never exposed).
    pub saved_secret_keys: Vec<String>,
    /// Safe redacted previews (e.g. `sk-a••••Ikfr` or `INVALID_URL`) per saved secret key.
    pub saved_secret_hints: HashMap<String, String>,
}

impl From<SystemTelemetry> for SystemStatus {
    fn from(tel: SystemTelemetry) -> Self {
        Self {
            version: tel.version,
            ffmpeg_version: tel.ffmpeg_version,
            ffmpeg_error: tel.ffmpeg_error,
            config: tel.config,
            credentials: tel.credentials,
            whisper_status: tel.whisper_status,
            saved_secret_keys: tel.saved_secret_keys,
            saved_secret_hints: tel.saved_secret_hints,
        }
    }
}
