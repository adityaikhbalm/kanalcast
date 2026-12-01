use crate::application::{
    ClipRendererPort, FileDialogPort, ProjectImporterPort, SeoAnalysisPort,
    TelemetryRepositoryPort,
};
use crate::domain::{DomainError, RenderJob, Validated};
use crate::infrastructure::ffmpeg_decoder::FfmpegFrameDecoder;
use kanalcast_core::analytics::build_algorithm_report;
use kanalcast_core::config::{AppConfig, SecretStore, db_path};
use kanalcast_core::db::Database;
use kanalcast_core::media::MediaEngine;
use kanalcast_core::models::{
    AlgorithmReport, ClipResult, PlatformCredentialStatus, ProjectImport, ScheduledJob, SeoPackage,
    TitleScore,
};
use kanalcast_core::seo::{generate_seo_package, import_project, score_title};
use std::path::{Path, PathBuf};

/// Production adapter backed by `AppConfig`, OS Keyring (`SecretStore`), SQLite (`Database`), and FFmpeg probe.
#[derive(Default)]
pub struct CoreTelemetryRepository;

impl TelemetryRepositoryPort for CoreTelemetryRepository {
    fn load_config(&self) -> AppConfig {
        AppConfig::load().unwrap_or_default()
    }

    fn check_ffmpeg(&self, cfg: &AppConfig) -> Option<String> {
        MediaEngine::from_config(cfg).check_ffmpeg().ok()
    }

    fn load_credentials(&self, cfg: &AppConfig) -> Vec<PlatformCredentialStatus> {
        SecretStore::status_report(cfg)
    }

    fn load_algorithm_report(&self, cfg: &AppConfig) -> AlgorithmReport {
        let snapshots = db_path()
            .ok()
            .and_then(|p| Database::open(&p).ok())
            .and_then(|d| d.latest_metrics(None).ok())
            .unwrap_or_default();
        build_algorithm_report(&snapshots, &cfg.timezone)
    }

    fn load_jobs(&self) -> Vec<ScheduledJob> {
        db_path()
            .ok()
            .and_then(|p| Database::open(&p).ok())
            .and_then(|d| d.list_jobs(None).ok())
            .unwrap_or_default()
    }

    fn load_latest_project(&self) -> Option<ProjectImport> {
        db_path()
            .ok()
            .and_then(|p| Database::open(&p).ok())
            .and_then(|d| d.list_projects().ok())
            .and_then(|list| list.into_iter().next())
    }
}

/// Production project importer + FFmpeg 16:9 sample generator adapter.
#[derive(Default)]
pub struct CoreProjectImporter;

impl ProjectImporterPort for CoreProjectImporter {
    fn import_project(&self, path: &Path, cfg: &AppConfig) -> Result<ProjectImport, DomainError> {
        import_project(path, cfg).map_err(|e| DomainError::ImportFailed(e.to_string()))
    }

    fn generate_demo_video(&self, ffmpeg_bin: &str) -> Result<PathBuf, DomainError> {
        FfmpegFrameDecoder::generate_demo_video(ffmpeg_bin)
    }
}

/// Production vertical clip renderer adapter delegating to `kanalcast_core::media::MediaEngine`.
#[derive(Default)]
pub struct CoreClipRenderer;

impl ClipRendererPort for CoreClipRenderer {
    fn render_vertical_clip(
        &self,
        cfg: &AppConfig,
        job: RenderJob<Validated>,
        output_path: &Path,
    ) -> Result<ClipResult, DomainError> {
        let (input_path, preset) = job.into_preset_and_path();
        let engine = MediaEngine::from_config(cfg);
        engine
            .render_vertical_clip(&input_path, output_path, &preset, None)
            .map_err(|e| DomainError::RenderFailed(e.to_string()))
    }
}

/// Production SEO package generator and CTR title linter backed by `kanalcast-core`.
#[derive(Default)]
pub struct CoreSeoAnalyzer;

impl SeoAnalysisPort for CoreSeoAnalyzer {
    fn generate_seo_package(&self, project: &ProjectImport, cfg: &AppConfig) -> SeoPackage {
        generate_seo_package(project, cfg)
    }

    fn score_title(&self, title: &str) -> TitleScore {
        score_title(title)
    }
}

/// Native OS file and folder picker adapter backed by `rfd`.
#[derive(Default)]
pub struct RfdFileDialogAdapter;

impl FileDialogPort for RfdFileDialogAdapter {
    fn pick_video_file(&self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("Video Files", &["mp4", "mov", "mkv", "webm"])
            .pick_file()
    }

    fn pick_project_folder(&self) -> Option<PathBuf> {
        rfd::FileDialog::new().pick_folder()
    }
}
