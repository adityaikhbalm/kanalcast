use crate::application::{
    ClipRendererPort, FileDialogPort, ProjectImporterPort, SeoAnalysisPort,
    TelemetryRepositoryPort,
};
use crate::domain::{AppBoundaryError, RenderRequest, Validated};
use crate::infrastructure::ffmpeg_decoder::FfmpegFrameDecoder;
use kanalcast_core::analytics::build_algorithm_report;
use kanalcast_core::application::{CoreServices, LocalCorePorts};
use kanalcast_core::config::{AppConfig, SecretStore};
use kanalcast_core::media::MediaEngine;
use kanalcast_core::models::{
    AlgorithmReport, ClipResult, PlatformCredentialStatus, ProjectImport, ScheduledJob, SeoPackage,
    TitleScore,
};
use kanalcast_core::ports::{CorePorts, MediaProcessorPort};
use kanalcast_core::seo::{generate_seo_package, import_project, score_title};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Production adapter backed by shared `CoreServices<LocalCorePorts>` (config, keyring, SQLite, FFmpeg).
pub struct CoreTelemetryRepository {
    services: Option<Arc<CoreServices<LocalCorePorts>>>,
}

impl CoreTelemetryRepository {
    #[must_use]
    pub fn new(services: Option<Arc<CoreServices<LocalCorePorts>>>) -> Self {
        Self { services }
    }
}

impl TelemetryRepositoryPort for CoreTelemetryRepository {
    fn load_config(&self) -> AppConfig {
        self.services
            .as_ref()
            .and_then(|s| s.load_system_telemetry(env!("CARGO_PKG_VERSION")).ok())
            .map(|t| t.config)
            .or_else(|| AppConfig::load().ok())
            .unwrap_or_default()
    }

    fn save_config(&self, config: AppConfig) -> Result<AppConfig, AppBoundaryError> {
        if let Some(ref svc) = self.services {
            svc.save_validated_config(config)
                .map_err(|e| AppBoundaryError::ConfigSaveFailed(e.to_string()))
        } else {
            config
                .save()
                .map_err(|e| AppBoundaryError::ConfigSaveFailed(e.to_string()))?;
            Ok(config)
        }
    }

    fn check_ffmpeg(&self, cfg: &AppConfig) -> Option<String> {
        MediaEngine::from_config(cfg).check_ffmpeg().ok()
    }

    fn load_credentials(&self, cfg: &AppConfig) -> Vec<PlatformCredentialStatus> {
        SecretStore::status_report(cfg)
    }

    fn load_algorithm_report(&self, cfg: &AppConfig) -> AlgorithmReport {
        self.services
            .as_ref()
            .and_then(|s| s.build_algorithm_report().ok())
            .unwrap_or_else(|| build_algorithm_report(&[], &cfg.timezone))
    }

    fn load_jobs(&self) -> Vec<ScheduledJob> {
        self.services
            .as_ref()
            .and_then(|s| s.list_jobs().ok())
            .unwrap_or_default()
    }

    fn load_projects(&self) -> Vec<ProjectImport> {
        self.services
            .as_ref()
            .and_then(|s| s.list_projects().ok())
            .unwrap_or_default()
    }
}

/// Production project importer + FFmpeg 16:9 sample generator adapter.
pub struct CoreProjectImporter {
    services: Option<Arc<CoreServices<LocalCorePorts>>>,
}

impl CoreProjectImporter {
    #[must_use]
    pub fn new(services: Option<Arc<CoreServices<LocalCorePorts>>>) -> Self {
        Self { services }
    }
}

impl ProjectImporterPort for CoreProjectImporter {
    fn import_project(
        &self,
        path: &Path,
        cfg: &AppConfig,
    ) -> Result<ProjectImport, AppBoundaryError> {
        if let Some(ref svc) = self.services {
            svc.import_and_save_project(path)
                .map_err(|e| AppBoundaryError::ImportFailed(e.to_string()))
        } else {
            import_project(path, cfg).map_err(|e| AppBoundaryError::ImportFailed(e.to_string()))
        }
    }

    fn generate_demo_video(&self, ffmpeg_bin: &str) -> Result<PathBuf, AppBoundaryError> {
        FfmpegFrameDecoder::generate_demo_video(ffmpeg_bin)
    }
}

/// Production vertical clip renderer adapter delegating through shared `kanalcast_core` media port.
pub struct CoreClipRenderer {
    services: Option<Arc<CoreServices<LocalCorePorts>>>,
}

impl CoreClipRenderer {
    #[must_use]
    pub fn new(services: Option<Arc<CoreServices<LocalCorePorts>>>) -> Self {
        Self { services }
    }
}

impl ClipRendererPort for CoreClipRenderer {
    fn render_vertical_clip(
        &self,
        cfg: &AppConfig,
        request: RenderRequest<Validated>,
        output_dir: &Path,
    ) -> Result<ClipResult, AppBoundaryError> {
        if let Some(ref svc) = self.services {
            svc.ports()
                .media()
                .render_clip(request, cfg, output_dir, None, None, None)
                .map_err(|e| AppBoundaryError::RenderFailed(e.to_string()))
        } else {
            let (input_path, preset) = request.into_preset_and_path();
            let stamp = chrono::Utc::now().format("%H%M%S");
            let output_path = output_dir.join(format!("iced_clip_{stamp}.mp4"));
            MediaEngine::from_config(cfg)
                .render_vertical_clip(&input_path, &output_path, &preset, None)
                .map_err(|e| AppBoundaryError::RenderFailed(e.to_string()))
        }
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
