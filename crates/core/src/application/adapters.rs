use crate::config::{AppConfig, SecretKey, SecretStore};
use crate::db::Database;
use crate::domain::{RenderRequest, Validated};
use crate::error::Result;
use crate::media::MediaEngine;
use crate::models::{
    ClipResult, FaceTrackKeyframe, Platform, PlatformCredentialStatus, ProjectImport,
    ScheduledJob, VideoMetricSnapshot, WhisperStatus, WordTimestamp,
};
use crate::ports::{
    ConfigStorePort, CorePorts, JobRepositoryPort, MediaProcessorPort, MetricsRepositoryPort,
    ProjectRepositoryPort, SecretVaultPort, VaultStatusSnapshot,
};
use crate::seo::import_project;
use crate::whisper::whisper_status;
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Default, Clone, Copy)]
pub struct LocalConfigStore;

impl ConfigStorePort for LocalConfigStore {
    fn load_config(&self) -> Result<AppConfig> {
        AppConfig::load()
    }

    fn save_config(&self, config: &AppConfig) -> Result<()> {
        config.save()
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct LocalSecretVault;

impl SecretVaultPort for LocalSecretVault {
    fn saved_secret_keys(&self) -> Vec<String> {
        let hints = SecretStore::snapshot_secret_hints();
        SecretKey::ALL
            .iter()
            .filter(|k| hints.contains_key(k))
            .map(|k| k.env_name().to_string())
            .collect()
    }

    fn saved_secret_hints(&self) -> HashMap<String, String> {
        let hints = SecretStore::snapshot_secret_hints();
        SecretKey::ALL
            .iter()
            .filter_map(|k| {
                hints
                    .get(k)
                    .filter(|h| !h.is_empty())
                    .map(|h| (k.env_name().to_string(), h.clone()))
            })
            .collect()
    }

    fn credential_statuses(&self, config: &AppConfig) -> Vec<PlatformCredentialStatus> {
        SecretStore::status_report(config)
    }

    fn status_snapshot(&self, config: &AppConfig) -> VaultStatusSnapshot {
        let (credentials, saved_keys, saved_hints) =
            SecretStore::status_and_saved_key_hints(config);
        VaultStatusSnapshot {
            credentials,
            saved_keys,
            saved_hints,
        }
    }
}

#[derive(Clone)]
pub struct LocalDbRepository {
    db: Arc<Database>,
}

impl LocalDbRepository {
    #[must_use]
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

impl ProjectRepositoryPort for LocalDbRepository {
    fn find_by_source(&self, probe: &ProjectImport) -> Result<Option<ProjectImport>> {
        self.db.find_project_by_source(probe)
    }

    fn upsert_project(&self, project: &ProjectImport) -> Result<()> {
        self.db.upsert_project(project)
    }

    fn list_projects(&self) -> Result<Vec<ProjectImport>> {
        self.db.list_projects()
    }

    fn delete_project(&self, id: &str) -> Result<bool> {
        let existed = self.db.list_projects()?.iter().any(|p| p.id == id);
        self.db.delete_project(id)?;
        Ok(existed)
    }
}

impl JobRepositoryPort for LocalDbRepository {
    fn list_jobs(&self) -> Result<Vec<ScheduledJob>> {
        self.db.list_jobs(None)
    }

    fn upsert_job(&self, job: &ScheduledJob) -> Result<()> {
        self.db.upsert_job(job)
    }

    fn delete_job(&self, id: &str) -> Result<bool> {
        let existed = self.db.get_job(id)?.is_some();
        self.db.delete_job(id)?;
        Ok(existed)
    }
}

impl MetricsRepositoryPort for LocalDbRepository {
    fn latest_metrics(&self, platform: Option<Platform>) -> Result<Vec<VideoMetricSnapshot>> {
        self.db.latest_metrics(platform)
    }

    fn get_insight_cache(&self, key: &str) -> Result<Option<(String, DateTime<Utc>)>> {
        self.db.get_insight_cache(key)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct LocalMediaProcessor;

impl MediaProcessorPort for LocalMediaProcessor {
    fn ffmpeg_version(&self, config: &AppConfig) -> Result<String> {
        MediaEngine::from_config(config).check_ffmpeg()
    }

    fn whisper_status(&self, config: &AppConfig) -> WhisperStatus {
        whisper_status(config)
    }

    fn import_project(&self, path: &Path, config: &AppConfig) -> Result<ProjectImport> {
        import_project(path, config)
    }

    fn render_clip(
        &self,
        request: RenderRequest<Validated>,
        config: &AppConfig,
        output_dir: &Path,
        srt_path: Option<&Path>,
        words_override: Option<&[WordTimestamp]>,
        track_keyframes: Option<&[FaceTrackKeyframe]>,
    ) -> Result<ClipResult> {
        let (source_path, mut preset) = request.into_preset_and_path();
        if preset.vision_subject_mode.is_none() {
            preset.vision_subject_mode = Some(config.vision_subject_mode.clone());
        }
        if preset.vision_model_tier.is_none() {
            preset.vision_model_tier = Some(config.vision_model_tier.clone());
        }
        if let Some(kf) = track_keyframes {
            preset.custom_track_keyframes = Some(kf.to_vec());
        }

        let sanitized_label: String = preset
            .label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let stem = sanitized_label.trim_matches('_');
        let stem = if stem.is_empty() { "clip" } else { stem };
        let short_id = &Uuid::new_v4().simple().to_string()[..8];
        let output_path = output_dir.join(format!("{stem}_{short_id}.mp4"));

        MediaEngine::from_config(config).render_vertical_clip_with_progress(
            &source_path,
            &output_path,
            &preset,
            srt_path,
            words_override,
            |_| {},
        )
    }
}

/// Concrete local production bundle binding SQLite, Config/Keyring, FFmpeg, and Whisper.
#[derive(Clone)]
pub struct LocalCorePorts {
    config: LocalConfigStore,
    secrets: LocalSecretVault,
    db_repo: LocalDbRepository,
    media: LocalMediaProcessor,
}

impl LocalCorePorts {
    #[must_use]
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            config: LocalConfigStore,
            secrets: LocalSecretVault,
            db_repo: LocalDbRepository::new(db),
            media: LocalMediaProcessor,
        }
    }
}

impl CorePorts for LocalCorePorts {
    type Config = LocalConfigStore;
    type Secrets = LocalSecretVault;
    type Projects = LocalDbRepository;
    type Jobs = LocalDbRepository;
    type Metrics = LocalDbRepository;
    type Media = LocalMediaProcessor;

    fn config(&self) -> &Self::Config {
        &self.config
    }

    fn secrets(&self) -> &Self::Secrets {
        &self.secrets
    }

    fn projects(&self) -> &Self::Projects {
        &self.db_repo
    }

    fn jobs(&self) -> &Self::Jobs {
        &self.db_repo
    }

    fn metrics(&self) -> &Self::Metrics {
        &self.db_repo
    }

    fn media(&self) -> &Self::Media {
        &self.media
    }
}
