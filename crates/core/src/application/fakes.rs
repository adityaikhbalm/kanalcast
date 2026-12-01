use crate::application::services::CoreServices;
use crate::config::AppConfig;
use crate::domain::{ClipBuilderMode, ClipRange, DomainError, PanOffset, RenderRequest, Validated};
use crate::error::{KanalCastError, Result};
use crate::models::{
    ClipResult, FaceTrackKeyframe, Platform, PlatformCredentialStatus, ProjectImport,
    ScheduledJob, VerticalCropMode, VideoMetricSnapshot, WhisperStatus, WordTimestamp,
    YoutubeTrendingPulse, YoutubeTrendingSample,
};
use crate::ports::{
    ConfigStorePort, CorePorts, JobRepositoryPort, MediaProcessorPort, MetricsRepositoryPort,
    ProjectRepositoryPort, SecretVaultPort,
};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Default)]
pub struct FakeConfigStore {
    config: Mutex<AppConfig>,
}

impl ConfigStorePort for FakeConfigStore {
    fn load_config(&self) -> Result<AppConfig> {
        let guard = self
            .config
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        Ok(guard.clone())
    }

    fn save_config(&self, config: &AppConfig) -> Result<()> {
        let mut guard = self
            .config
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        *guard = config.clone();
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeSecretVault {
    keys: Vec<String>,
    hints: HashMap<String, String>,
}

impl SecretVaultPort for FakeSecretVault {
    fn saved_secret_keys(&self) -> Vec<String> {
        self.keys.clone()
    }

    fn saved_secret_hints(&self) -> HashMap<String, String> {
        self.hints.clone()
    }

    fn credential_statuses(&self, config: &AppConfig) -> Vec<PlatformCredentialStatus> {
        vec![PlatformCredentialStatus {
            platform: "youtube".into(),
            configured: !config.timezone.is_empty(),
            has_token: !self.keys.is_empty(),
            mode: "FakeTest".into(),
            details: "In-memory vault".into(),
            expires_at: None,
            token_lifecycle: None,
        }]
    }
}

#[derive(Default)]
pub struct FakeProjectRepo {
    projects: Mutex<Vec<ProjectImport>>,
}

impl ProjectRepositoryPort for FakeProjectRepo {
    fn find_by_source(&self, probe: &ProjectImport) -> Result<Option<ProjectImport>> {
        let guard = self
            .projects
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        Ok(guard
            .iter()
            .find(|p| p.root_dir == probe.root_dir && p.master_video_path == probe.master_video_path)
            .cloned())
    }

    fn upsert_project(&self, project: &ProjectImport) -> Result<()> {
        let mut guard = self
            .projects
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        if let Some(existing) = guard.iter_mut().find(|p| p.id == project.id) {
            *existing = project.clone();
        } else {
            guard.push(project.clone());
        }
        Ok(())
    }

    fn list_projects(&self) -> Result<Vec<ProjectImport>> {
        let guard = self
            .projects
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        Ok(guard.clone())
    }

    fn delete_project(&self, id: &str) -> Result<bool> {
        let mut guard = self
            .projects
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        let before = guard.len();
        guard.retain(|p| p.id != id);
        Ok(guard.len() < before)
    }
}

#[derive(Default)]
pub struct FakeJobRepo {
    jobs: Mutex<Vec<ScheduledJob>>,
}

impl JobRepositoryPort for FakeJobRepo {
    fn list_jobs(&self) -> Result<Vec<ScheduledJob>> {
        let guard = self
            .jobs
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        Ok(guard.clone())
    }

    fn upsert_job(&self, job: &ScheduledJob) -> Result<()> {
        let mut guard = self
            .jobs
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        if let Some(existing) = guard.iter_mut().find(|j| j.id == job.id) {
            *existing = job.clone();
        } else {
            guard.push(job.clone());
        }
        Ok(())
    }

    fn delete_job(&self, id: &str) -> Result<bool> {
        let mut guard = self
            .jobs
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        let before = guard.len();
        guard.retain(|j| j.id != id);
        Ok(guard.len() < before)
    }
}

#[derive(Default)]
pub struct FakeMetricsRepo {
    metrics: Mutex<Vec<VideoMetricSnapshot>>,
    cache: Mutex<HashMap<String, (String, DateTime<Utc>)>>,
}

impl MetricsRepositoryPort for FakeMetricsRepo {
    fn latest_metrics(&self, platform: Option<Platform>) -> Result<Vec<VideoMetricSnapshot>> {
        let guard = self
            .metrics
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        Ok(match platform {
            Some(p) => guard.iter().filter(|m| m.platform == p).cloned().collect(),
            None => guard.clone(),
        })
    }

    fn get_insight_cache(&self, key: &str) -> Result<Option<(String, DateTime<Utc>)>> {
        let guard = self
            .cache
            .lock()
            .map_err(|_| KanalCastError::Config("poisoned".into()))?;
        Ok(guard.get(key).cloned())
    }
}

pub struct FakeMediaProcessor {
    pub fail_ffmpeg: bool,
    pub render_calls: AtomicUsize,
}

impl Default for FakeMediaProcessor {
    fn default() -> Self {
        Self {
            fail_ffmpeg: false,
            render_calls: AtomicUsize::new(0),
        }
    }
}

impl MediaProcessorPort for FakeMediaProcessor {
    fn ffmpeg_version(&self, _config: &AppConfig) -> Result<String> {
        if self.fail_ffmpeg {
            Err(KanalCastError::Media("ffmpeg binary missing".into()))
        } else {
            Ok("ffmpeg version 7.1-fake".into())
        }
    }

    fn whisper_status(&self, config: &AppConfig) -> WhisperStatus {
        WhisperStatus {
            mode: config.whisper_mode.clone(),
            ready: true,
            ..WhisperStatus::default()
        }
    }

    fn import_project(&self, path: &Path, _config: &AppConfig) -> Result<ProjectImport> {
        Ok(ProjectImport {
            id: "fake-proj-1".into(),
            name: "Imported Demo".into(),
            root_dir: path.parent().unwrap_or(path).to_string_lossy().into_owned(),
            master_video_path: Some(path.to_string_lossy().into_owned()),
            share_video_path: None,
            narration_text: "Halo kreator".into(),
            chapters: Vec::new(),
            recommended_clips: Vec::new(),
            probe: None,
            created_at: Utc::now(),
        })
    }

    fn render_clip(
        &self,
        request: RenderRequest<Validated>,
        _config: &AppConfig,
        output_dir: &Path,
        _srt_path: Option<&Path>,
        _words_override: Option<&[WordTimestamp]>,
        track_keyframes: Option<&[FaceTrackKeyframe]>,
    ) -> Result<ClipResult> {
        self.render_calls.fetch_add(1, Ordering::SeqCst);
        let range = request.range();
        Ok(ClipResult {
            output_path: output_dir.join("out_9x16.mp4").to_string_lossy().into_owned(),
            thumbnail_path: None,
            duration_sec: range.duration_sec(),
            width: 1080,
            height: 1920,
            size_bytes: 2048,
            face_tracked: track_keyframes.is_some() || request.preset().auto_track_face,
            karaoke_burned: request.preset().burn_subtitles,
            encoder_used: "libx264-fake".into(),
            silence_removed_sec: 0.0,
            voice_enhanced: request.preset().voice_enhance,
            bgm_mixed: false,
            word_level_synced: false,
        })
    }
}

#[derive(Default)]
pub struct TestCorePorts {
    pub config: FakeConfigStore,
    pub secrets: FakeSecretVault,
    pub projects: FakeProjectRepo,
    pub jobs: FakeJobRepo,
    pub metrics: FakeMetricsRepo,
    pub media: FakeMediaProcessor,
}

impl CorePorts for TestCorePorts {
    type Config = FakeConfigStore;
    type Secrets = FakeSecretVault;
    type Projects = FakeProjectRepo;
    type Jobs = FakeJobRepo;
    type Metrics = FakeMetricsRepo;
    type Media = FakeMediaProcessor;

    fn config(&self) -> &Self::Config {
        &self.config
    }

    fn secrets(&self) -> &Self::Secrets {
        &self.secrets
    }

    fn projects(&self) -> &Self::Projects {
        &self.projects
    }

    fn jobs(&self) -> &Self::Jobs {
        &self.jobs
    }

    fn metrics(&self) -> &Self::Metrics {
        &self.metrics
    }

    fn media(&self) -> &Self::Media {
        &self.media
    }
}

#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn load_system_telemetry_uses_single_pass_status_snapshot() {
        let mut ports = TestCorePorts::default();
        ports.secrets.keys.push("GEMINI_API_KEY".into());
        ports
            .secrets
            .hints
            .insert("GEMINI_API_KEY".into(), "AIza••••9876".into());

        let direct = ports.secrets().status_snapshot(&AppConfig::default());
        assert_eq!(direct.saved_keys, vec!["GEMINI_API_KEY"]);
        assert_eq!(
            direct.saved_hints.get("GEMINI_API_KEY").map(String::as_str),
            Some("AIza••••9876")
        );
        assert_eq!(direct.credentials.len(), 1);
    }

    #[test]
    fn load_system_telemetry_handles_ffmpeg_success_and_error() {
        let mut ports = TestCorePorts::default();
        ports.secrets.keys.push("YOUTUBE_CLIENT_ID".into());
        ports
            .secrets
            .hints
            .insert("YOUTUBE_CLIENT_ID".into(), "1234••••abcd".into());

        let svc = CoreServices::new(ports);
        let ok_tel = svc.load_system_telemetry("0.3.2").expect("telemetry ok");
        assert_eq!(ok_tel.ffmpeg_version.as_deref(), Some("ffmpeg version 7.1-fake"));
        assert!(ok_tel.ffmpeg_error.is_none());
        assert_eq!(ok_tel.saved_secret_keys, vec!["YOUTUBE_CLIENT_ID"]);

        let mut bad_ports = TestCorePorts::default();
        bad_ports.media.fail_ffmpeg = true;
        let bad_svc = CoreServices::new(bad_ports);
        let err_tel = bad_svc
            .load_system_telemetry("0.3.2")
            .expect("telemetry graceful degradation");
        assert!(err_tel.ffmpeg_version.is_none());
        assert!(err_tel
            .ffmpeg_error
            .as_deref()
            .is_some_and(|e| e.contains("missing")));
    }

    #[test]
    fn build_algorithm_report_reads_metrics_and_insight_cache() {
        let ports = TestCorePorts::default();
        let pulse = YoutubeTrendingPulse {
            region_code: "ID".into(),
            fetched_at: Utc::now(),
            samples: vec![YoutubeTrendingSample {
                published_at: Utc::now(),
                views_per_hour: 1500.0,
            }],
        };
        let pulse_json = serde_json::to_string(&pulse).unwrap();
        let ig_hours: Vec<u64> = (0..24).map(|h| (h + 1) * 10).collect();
        let ig_json = serde_json::to_string(&ig_hours).unwrap();
        {
            let mut cache = ports.metrics.cache.lock().unwrap();
            cache.insert("youtube_trending_pulse".into(), (pulse_json, Utc::now()));
            cache.insert("instagram_online_followers".into(), (ig_json, Utc::now()));
        }
        {
            let mut snaps = ports.metrics.metrics.lock().unwrap();
            snaps.push(VideoMetricSnapshot {
                id: "m1".into(),
                platform: Platform::Youtube,
                remote_post_id: "vid1".into(),
                title: "Tutorial".into(),
                published_at: Utc::now(),
                captured_at: Utc::now(),
                views: 5000,
                likes: 250,
                comments: 40,
                shares: 25,
                saves: 15,
                reach: 4800,
                watch_time_minutes: 600.0,
                avg_view_duration_sec: 180.0,
                avg_view_percentage: 62.0,
                duration_sec: 290.0,
                subs_gained: 12,
                traffic_sources: HashMap::new(),
                retention_curve: Vec::new(),
            });
        }

        let svc = CoreServices::new(ports);
        let report = svc.build_algorithm_report().expect("report built");
        assert_eq!(report.timezone, "Asia/Jakarta");
        assert!(report.instagram_online_followers.is_some());
        assert!(!report.industry_heatmaps.is_empty());
    }

    #[test]
    fn project_lifecycle_deduplicates_lists_and_deletes() {
        let svc = CoreServices::new(TestCorePorts::default());
        let first = svc
            .import_and_save_project(Path::new("D:\\Videos\\ep1.mp4"))
            .expect("import 1");
        let second = svc
            .import_and_save_project(Path::new("D:\\Videos\\ep1.mp4"))
            .expect("import 2 reuses id");
        assert_eq!(first.id, second.id);
        assert_eq!(svc.list_projects().unwrap().len(), 1);
        assert!(svc.delete_project(&first.id).unwrap());
        assert!(svc.list_projects().unwrap().is_empty());
        assert!(!svc.delete_project(&first.id).unwrap());
    }

    #[test]
    fn render_validated_clip_blocks_invalid_draft_before_media_port() {
        let svc = CoreServices::new(TestCorePorts::default());
        let range = ClipRange::try_new(2.0, 12.0).unwrap();
        let bad_draft = RenderRequest::new(
            PathBuf::new(),
            "c1".into(),
            range,
            VerticalCropMode::Crop,
            PanOffset::CENTER,
            false,
            ClipBuilderMode::Standalone,
            Vec::new(),
            false,
        );
        let err = svc
            .render_validated_clip(bad_draft, Path::new("out"), None, None, None)
            .unwrap_err();
        assert!(err.to_string().contains("empty"));
        assert_eq!(svc.ports().media().render_calls.load(Ordering::SeqCst), 0);

        let good_draft = RenderRequest::new(
            PathBuf::from("input.mp4"),
            "c2".into(),
            range,
            VerticalCropMode::PadBlur,
            PanOffset::clamped(0.25),
            true,
            ClipBuilderMode::Standalone,
            Vec::new(),
            false,
        )
        .with_subtitle_and_dsp(true, "cobalt", true, true);

        let ok = svc
            .render_validated_clip(good_draft, Path::new("out"), None, None, None)
            .expect("render ok");
        assert_eq!(svc.ports().media().render_calls.load(Ordering::SeqCst), 1);
        assert_eq!(ok.width, 1080);
        assert_eq!(ok.height, 1920);
        assert!(ok.face_tracked);
        assert!(ok.karaoke_burned);
        assert!(ok.voice_enhanced);
    }

    #[test]
    fn save_validated_config_rejects_empty_or_invalid_timezone() {
        let svc = CoreServices::new(TestCorePorts::default());
        let mut bad_cfg = AppConfig {
            timezone: "   ".into(),
            ..AppConfig::default()
        };
        assert!(svc.save_validated_config(bad_cfg.clone()).is_err());

        bad_cfg.timezone = "Mars/Olympus_Mons".into();
        let err = svc.save_validated_config(bad_cfg.clone()).unwrap_err();
        assert_eq!(
            err.to_string(),
            KanalCastError::from(DomainError::InvalidTimezone {
                timezone: "Mars/Olympus_Mons".into()
            })
            .to_string()
        );

        bad_cfg.timezone = "  Asia/Makassar ".into();
        let saved = svc
            .save_validated_config(bad_cfg)
            .expect("valid iana timezone");
        assert_eq!(saved.timezone, "Asia/Makassar");
    }
}
