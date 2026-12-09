use crate::analytics::build_algorithm_report_localized;
use crate::config::{AppConfig, SecretStore};
use crate::db::Database;
use crate::error::{KanalCastError, Result};
use crate::media::MediaEngine;
use crate::models::{
    AlgorithmReport, PlatformCredentialStatus, ProjectImport, WhisperStatus, YoutubeTrendingPulse,
};
use crate::seo::import_project;
use crate::whisper::whisper_status;
use chrono_tz::Tz;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Unified system telemetry snapshot for Desktop UI & CLI status commands.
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

/// Concrete application service coordinating local SQLite, AppConfig, SecretStore, and MediaEngine.
#[derive(Clone)]
pub struct CoreServices {
    db: Arc<Database>,
}

impl CoreServices {
    #[must_use]
    pub const fn new(db: Arc<Database>) -> Self {
        Self { db }
    }

    pub fn load_system_telemetry(&self, app_version: &str) -> Result<SystemTelemetry> {
        let config = AppConfig::load()?;
        let media = MediaEngine::from_config(&config);
        let (ffmpeg_version, ffmpeg_error) = match media.check_ffmpeg() {
            Ok(v) => (Some(v), None),
            Err(err) => (None, Some(err.to_string())),
        };
        let (credentials, saved_secret_keys, saved_secret_hints) =
            SecretStore::status_and_saved_key_hints(&config);
        let whisper = whisper_status(&config);

        Ok(SystemTelemetry {
            version: app_version.to_string(),
            ffmpeg_version,
            ffmpeg_error,
            config,
            credentials,
            whisper_status: whisper,
            saved_secret_keys,
            saved_secret_hints,
        })
    }

    pub fn build_algorithm_report(&self) -> Result<AlgorithmReport> {
        let config = AppConfig::load()?;
        self.build_algorithm_report_with_config(&config)
    }

    pub fn build_algorithm_report_with_config(&self, config: &AppConfig) -> Result<AlgorithmReport> {
        let snaps = self.db.latest_metrics(None)?;
        let (ig_online, ig_updated) = match self.db.get_insight_cache("instagram_online_followers") {
            Ok(Some((json, dt))) => (serde_json::from_str::<Vec<u64>>(&json).ok(), Some(dt)),
            _ => (None, None),
        };
        let yt_pulse = match self.db.get_insight_cache("youtube_trending_pulse") {
            Ok(Some((json, _dt))) => serde_json::from_str::<YoutubeTrendingPulse>(&json).ok(),
            _ => None,
        };

        Ok(build_algorithm_report_localized(
            &snaps,
            &config.timezone,
            ig_online,
            ig_updated,
            yt_pulse.as_ref(),
            &config.ui_language,
        ))
    }

    pub fn import_and_save_project(&self, path: &Path) -> Result<ProjectImport> {
        let config = AppConfig::load()?;
        let mut project = import_project(path, &config)?;
        if let Ok(Some(existing)) = self.db.find_project_by_source(&project) {
            project.id = existing.id;
        }
        self.db.upsert_project(&project)?;
        Ok(project)
    }

    pub fn save_validated_config(&self, mut config: AppConfig) -> Result<AppConfig> {
        let tz_trimmed = config.timezone.trim().to_string();
        if tz_trimmed.is_empty() || tz_trimmed.parse::<Tz>().is_err() {
            return Err(KanalCastError::Validation(format!(
                "Invalid IANA timezone '{tz_trimmed}'."
            )));
        }
        config.timezone = tz_trimmed;
        config.meta_page_id = config.meta_page_id.trim().to_string();
        config.meta_ig_user_id = config.meta_ig_user_id.trim().to_string();
        config.threads_user_id = config.threads_user_id.trim().to_string();
        config.tiktok_open_id = config.tiktok_open_id.trim().to_string();
        config.r2_account_id = config.r2_account_id.trim().to_string();
        config.r2_bucket = config.r2_bucket.trim().to_string();

        // Update atomically under the config RMW lock while preserving backend-owned OAuth
        // token metadata on disk so stale UI drafts can never erase token expiry/mode fields.
        AppConfig::update(|disk| {
            let yt_mode = disk.youtube_token_mode.clone();
            let yt_exp = disk.youtube_token_expires_at.clone();
            let meta_exp = disk.meta_token_expires_at.clone();
            let th_exp = disk.threads_token_expires_at.clone();
            let tt_exp = disk.tiktok_token_expires_at.clone();
            *disk = config.clone();
            disk.youtube_token_mode = yt_mode;
            disk.youtube_token_expires_at = yt_exp;
            disk.meta_token_expires_at = meta_exp;
            disk.threads_token_expires_at = th_exp;
            disk.tiktok_token_expires_at = tt_exp;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn algorithm_report_uses_real_sqlite_and_ui_language() {
        let db = Arc::new(Database::open_in_memory().expect("in-memory sqlite"));
        let svc = CoreServices::new(db);
        let cfg = AppConfig {
            timezone: "Asia/Jakarta".into(),
            ui_language: "en".into(),
            ..AppConfig::default()
        };
        let rep = svc
            .build_algorithm_report_with_config(&cfg)
            .expect("build report");
        assert_eq!(rep.data_mode, "no_data");
        assert_eq!(rep.timezone, "Asia/Jakarta");
        assert!(rep.diagnostics[0].summary.contains("No synced analytics"));
    }

    #[test]
    fn save_validated_config_rejects_invalid_timezone() {
        let db = Arc::new(Database::open_in_memory().expect("in-memory sqlite"));
        let svc = CoreServices::new(db);
        let bad = AppConfig {
            timezone: "Mars/Olympus_Mons".into(),
            ..AppConfig::default()
        };
        assert!(svc.save_validated_config(bad).is_err());
    }
}
