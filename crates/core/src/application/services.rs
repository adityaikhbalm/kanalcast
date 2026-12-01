use crate::analytics::build_algorithm_report_with_realtime;
use crate::config::AppConfig;
use crate::domain::{DomainError, Draft, RenderRequest};
use crate::error::Result;
use crate::models::{
    AlgorithmReport, ClipResult, FaceTrackKeyframe, PlatformCredentialStatus, ProjectImport,
    ScheduledJob, WhisperStatus, WordTimestamp, YoutubeTrendingPulse,
};
use crate::ports::{
    ConfigStorePort, CorePorts, JobRepositoryPort, MediaProcessorPort, MetricsRepositoryPort,
    ProjectRepositoryPort, SecretVaultPort,
};
use chrono_tz::Tz;
use std::collections::HashMap;
use std::path::Path;

/// Frontend-agnostic system status snapshot assembled from `CorePorts`.
#[derive(Debug, Clone)]
pub struct SystemTelemetry {
    pub version: String,
    pub ffmpeg_version: Option<String>,
    pub ffmpeg_error: Option<String>,
    pub config: AppConfig,
    pub credentials: Vec<PlatformCredentialStatus>,
    pub whisper_status: WhisperStatus,
    pub saved_secret_keys: Vec<String>,
    pub saved_secret_hints: HashMap<String, String>,
}

/// Statically-dispatched core application use-cases (`<P: CorePorts>` = zero vtable overhead).
#[derive(Debug, Clone)]
pub struct CoreServices<P: CorePorts> {
    ports: P,
}

impl<P: CorePorts> CoreServices<P> {
    #[must_use]
    pub const fn new(ports: P) -> Self {
        Self { ports }
    }

    #[must_use]
    pub const fn ports(&self) -> &P {
        &self.ports
    }

    pub fn load_system_telemetry(&self, app_version: &str) -> Result<SystemTelemetry> {
        let config = self.ports.config().load_config()?;
        let (ffmpeg_version, ffmpeg_error) = match self.ports.media().ffmpeg_version(&config) {
            Ok(v) => (Some(v), None),
            Err(err) => (None, Some(err.to_string())),
        };
        let credentials = self.ports.secrets().credential_statuses(&config);
        let whisper_status = self.ports.media().whisper_status(&config);
        let saved_secret_keys = self.ports.secrets().saved_secret_keys();
        let saved_secret_hints = self.ports.secrets().saved_secret_hints();

        Ok(SystemTelemetry {
            version: app_version.to_string(),
            ffmpeg_version,
            ffmpeg_error,
            config,
            credentials,
            whisper_status,
            saved_secret_keys,
            saved_secret_hints,
        })
    }

    pub fn build_algorithm_report(&self) -> Result<AlgorithmReport> {
        let config = self.ports.config().load_config()?;
        let snaps = self.ports.metrics().latest_metrics(None)?;
        let (ig_online, ig_updated) = match self
            .ports
            .metrics()
            .get_insight_cache("instagram_online_followers")
        {
            Ok(Some((json, dt))) => (serde_json::from_str::<Vec<u64>>(&json).ok(), Some(dt)),
            _ => (None, None),
        };
        let yt_pulse = match self
            .ports
            .metrics()
            .get_insight_cache("youtube_trending_pulse")
        {
            Ok(Some((json, _dt))) => serde_json::from_str::<YoutubeTrendingPulse>(&json).ok(),
            _ => None,
        };

        Ok(build_algorithm_report_with_realtime(
            &snaps,
            &config.timezone,
            ig_online,
            ig_updated,
            yt_pulse.as_ref(),
        ))
    }

    pub fn import_and_save_project(&self, path: &Path) -> Result<ProjectImport> {
        let config = self.ports.config().load_config()?;
        let mut project = self.ports.media().import_project(path, &config)?;
        if let Ok(Some(existing)) = self.ports.projects().find_by_source(&project) {
            project.id = existing.id;
        }
        self.ports.projects().upsert_project(&project)?;
        Ok(project)
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectImport>> {
        self.ports.projects().list_projects()
    }

    pub fn delete_project(&self, id: &str) -> Result<bool> {
        self.ports.projects().delete_project(id)
    }

    pub fn list_jobs(&self) -> Result<Vec<ScheduledJob>> {
        self.ports.jobs().list_jobs()
    }

    pub fn render_validated_clip(
        &self,
        draft: RenderRequest<Draft>,
        output_dir: &Path,
        srt_path: Option<&Path>,
        words_override: Option<&[WordTimestamp]>,
        track_keyframes: Option<&[FaceTrackKeyframe]>,
    ) -> Result<ClipResult> {
        let validated = draft.validate()?;
        let config = self.ports.config().load_config()?;
        self.ports.media().render_clip(
            validated,
            &config,
            output_dir,
            srt_path,
            words_override,
            track_keyframes,
        )
    }

    pub fn save_validated_config(&self, mut config: AppConfig) -> Result<AppConfig> {
        let tz_trimmed = config.timezone.trim().to_string();
        if tz_trimmed.is_empty() || tz_trimmed.parse::<Tz>().is_err() {
            return Err(DomainError::InvalidTimezone {
                timezone: tz_trimmed,
            }
            .into());
        }
        config.timezone = tz_trimmed;
        self.ports.config().save_config(&config)?;
        self.ports.config().load_config()
    }
}
