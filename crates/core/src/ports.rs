use crate::config::AppConfig;
use crate::domain::{RenderRequest, Validated};
use crate::error::Result;
use crate::models::{
    ClipResult, FaceTrackKeyframe, Platform, PlatformCredentialStatus, ProjectImport,
    ScheduledJob, VideoMetricSnapshot, WhisperStatus, WordTimestamp,
};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::path::Path;

/// Narrow persistence port for non-secret user configuration.
pub trait ConfigStorePort: Send + Sync + 'static {
    fn load_config(&self) -> Result<AppConfig>;
    fn save_config(&self, config: &AppConfig) -> Result<()>;
}

/// Single-pass secret status snapshot across all configured provider slots (never exposes raw secret values).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultStatusSnapshot {
    pub credentials: Vec<PlatformCredentialStatus>,
    pub saved_keys: Vec<String>,
    pub saved_hints: HashMap<String, String>,
}

/// Narrow secret status & credential readiness port (never exposes raw secret values).
pub trait SecretVaultPort: Send + Sync + 'static {
    fn saved_secret_keys(&self) -> Vec<String>;
    fn saved_secret_hints(&self) -> HashMap<String, String>;
    fn credential_statuses(&self, config: &AppConfig) -> Vec<PlatformCredentialStatus>;

    fn status_snapshot(&self, config: &AppConfig) -> VaultStatusSnapshot {
        VaultStatusSnapshot {
            credentials: self.credential_statuses(config),
            saved_keys: self.saved_secret_keys(),
            saved_hints: self.saved_secret_hints(),
        }
    }
}

/// Narrow project persistence repository port.
pub trait ProjectRepositoryPort: Send + Sync + 'static {
    fn find_by_source(&self, probe: &ProjectImport) -> Result<Option<ProjectImport>>;
    fn upsert_project(&self, project: &ProjectImport) -> Result<()>;
    fn list_projects(&self) -> Result<Vec<ProjectImport>>;
    fn delete_project(&self, id: &str) -> Result<bool>;
}

/// Narrow scheduled queue repository port.
pub trait JobRepositoryPort: Send + Sync + 'static {
    fn list_jobs(&self) -> Result<Vec<ScheduledJob>>;
    fn upsert_job(&self, job: &ScheduledJob) -> Result<()>;
    fn delete_job(&self, id: &str) -> Result<bool>;
}

/// Narrow analytics & platform insights repository port.
pub trait MetricsRepositoryPort: Send + Sync + 'static {
    fn latest_metrics(&self, platform: Option<Platform>) -> Result<Vec<VideoMetricSnapshot>>;
    fn get_insight_cache(&self, key: &str) -> Result<Option<(String, DateTime<Utc>)>>;
}

/// Narrow media & FFmpeg processing port accepting statically validated render requests.
pub trait MediaProcessorPort: Send + Sync + 'static {
    fn ffmpeg_version(&self, config: &AppConfig) -> Result<String>;
    fn whisper_status(&self, config: &AppConfig) -> WhisperStatus;
    fn import_project(&self, path: &Path, config: &AppConfig) -> Result<ProjectImport>;
    fn render_clip(
        &self,
        request: RenderRequest<Validated>,
        config: &AppConfig,
        output_dir: &Path,
        srt_path: Option<&Path>,
        words_override: Option<&[WordTimestamp]>,
        track_keyframes: Option<&[FaceTrackKeyframe]>,
    ) -> Result<ClipResult>;
}

/// Composite Hexagonal Port bundle allowing zero-cost static dispatch (`<P: CorePorts>`)
/// across CLI, Tauri desktop, Iced desktop, and in-memory test harnesses.
pub trait CorePorts: Send + Sync + 'static {
    type Config: ConfigStorePort;
    type Secrets: SecretVaultPort;
    type Projects: ProjectRepositoryPort;
    type Jobs: JobRepositoryPort;
    type Metrics: MetricsRepositoryPort;
    type Media: MediaProcessorPort;

    fn config(&self) -> &Self::Config;
    fn secrets(&self) -> &Self::Secrets;
    fn projects(&self) -> &Self::Projects;
    fn jobs(&self) -> &Self::Jobs;
    fn metrics(&self) -> &Self::Metrics;
    fn media(&self) -> &Self::Media;
}
