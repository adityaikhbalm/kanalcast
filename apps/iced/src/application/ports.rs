use crate::domain::{
    AppBoundaryError, FrameBuffer, FrameSequence, PlaybackPosition, RenderRequest, Validated,
    VideoDimensions,
};
use kanalcast_core::config::AppConfig;
use kanalcast_core::models::{
    AlgorithmReport, ClipResult, PlatformCredentialStatus, ProjectImport, ScheduledJob, SeoPackage,
    TitleScore,
};
use std::path::{Path, PathBuf};

/// Outbound port for local configuration, keyring status, SQLite queue, projects, and FFmpeg health.
pub trait TelemetryRepositoryPort {
    fn load_config(&self) -> AppConfig;
    fn save_config(&self, config: AppConfig) -> Result<AppConfig, AppBoundaryError>;
    fn check_ffmpeg(&self, cfg: &AppConfig) -> Option<String>;
    fn load_credentials(&self, cfg: &AppConfig) -> Vec<PlatformCredentialStatus>;
    fn load_algorithm_report(&self, cfg: &AppConfig) -> AlgorithmReport;
    fn load_jobs(&self) -> Vec<ScheduledJob>;
    fn load_projects(&self) -> Vec<ProjectImport>;
}

/// Outbound port for importing a local MP4/folder project or generating a sample 16:9 clip.
pub trait ProjectImporterPort {
    fn import_project(
        &self,
        path: &Path,
        cfg: &AppConfig,
    ) -> Result<ProjectImport, AppBoundaryError>;
    fn generate_demo_video(&self, ffmpeg_bin: &str) -> Result<PathBuf, AppBoundaryError>;
}

/// Outbound port for executing validated 9:16 vertical clip rendering.
pub trait ClipRendererPort {
    fn render_vertical_clip(
        &self,
        cfg: &AppConfig,
        request: RenderRequest<Validated>,
        output_dir: &Path,
    ) -> Result<ClipResult, AppBoundaryError>;
}

/// Outbound port for deterministic offline SEO packaging and real-time title CTR scoring.
pub trait SeoAnalysisPort {
    fn generate_seo_package(&self, project: &ProjectImport, cfg: &AppConfig) -> SeoPackage;
    fn score_title(&self, title: &str) -> TitleScore;
}

/// Outbound port for non-blocking background RGBA video frame decoding with cancellation.
pub trait FrameDecoderPort {
    fn decode_single_frame(
        &self,
        ffmpeg_bin: &str,
        path: PathBuf,
        target: PlaybackPosition,
        dims: VideoDimensions,
    );
    fn start_playback(
        &self,
        ffmpeg_bin: &str,
        path: PathBuf,
        start: PlaybackPosition,
        dims: VideoDimensions,
        fps: u32,
    );
    fn stop(&self);
    fn clear_latest(&self);
    fn take_latest_frame(&self, after_seq: FrameSequence) -> Option<FrameBuffer>;
}

/// Outbound port for native OS file and folder pickers.
pub trait FileDialogPort {
    fn pick_video_file(&self) -> Option<PathBuf>;
    fn pick_project_folder(&self) -> Option<PathBuf>;
}

/// Bundled static-dispatch capability trait wired once in Composition Root (`main.rs`).
pub trait RuntimePorts: Send + Sync + 'static {
    type Telemetry: TelemetryRepositoryPort + Send + Sync + 'static;
    type Importer: ProjectImporterPort + Send + Sync + 'static;
    type Renderer: ClipRendererPort + Send + Sync + 'static;
    type Seo: SeoAnalysisPort + Send + Sync + 'static;
    type Decoder: FrameDecoderPort + Send + Sync + 'static;
    type Dialog: FileDialogPort + Send + Sync + 'static;

    fn telemetry(&self) -> &Self::Telemetry;
    fn importer(&self) -> &Self::Importer;
    fn renderer(&self) -> &Self::Renderer;
    fn seo(&self) -> &Self::Seo;
    fn decoder(&self) -> &Self::Decoder;
    fn dialog(&self) -> &Self::Dialog;
}
