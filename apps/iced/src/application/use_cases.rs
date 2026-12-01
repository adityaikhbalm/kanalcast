use super::ports::{
    ClipRendererPort, FileDialogPort, FrameDecoderPort, ProjectImporterPort, RuntimePorts,
    SeoAnalysisPort, TelemetryRepositoryPort,
};
use super::state::{AppModel, TelemetrySnapshot};
use crate::domain::{
    AppBoundaryError, FrameBuffer, FrameSequence, PlaybackPosition, RenderRequest, Validated,
    VideoDimensions,
};
use kanalcast_core::config::AppConfig;
use kanalcast_core::http::kanalcast_temp_dir;
use kanalcast_core::models::{ClipResult, ProjectImport, SeoPackage};
use std::path::PathBuf;
use std::sync::Arc;

/// Application service orchestrating Clean Architecture use cases via static dispatch over `P: RuntimePorts`.
pub struct AppUseCases<P: RuntimePorts> {
    ports: Arc<P>,
}

impl<P: RuntimePorts> Clone for AppUseCases<P> {
    fn clone(&self) -> Self {
        Self {
            ports: Arc::clone(&self.ports),
        }
    }
}

impl<P: RuntimePorts> AppUseCases<P> {
    #[must_use]
    pub fn new(ports: Arc<P>) -> Self {
        Self { ports }
    }

    #[must_use]
    pub fn seo(&self) -> &P::Seo {
        self.ports.seo()
    }

    #[must_use]
    pub fn bootstrap(&self) -> (AppModel, Option<(String, PathBuf, PlaybackPosition, VideoDimensions)>) {
        let telemetry = self.refresh_telemetry();
        let initial_project = telemetry.projects.first().cloned().map(|proj| {
            let pkg = self
                .ports
                .seo()
                .generate_seo_package(&proj, &telemetry.config);
            (proj, pkg)
        });

        let model = AppModel::from_bootstrap(telemetry, initial_project, self.ports.seo());
        let initial_decode = model.studio.active_video_path().map(|path| {
            (
                model.telemetry.config.ffmpeg_bin.clone(),
                path,
                model.studio.playback_pos,
                model.studio.preview_dimensions(),
            )
        });

        (model, initial_decode)
    }

    #[must_use]
    pub fn refresh_telemetry(&self) -> TelemetrySnapshot {
        let t = self.ports.telemetry();
        let config = t.load_config();
        let ffmpeg_version = t.check_ffmpeg(&config);
        let credentials = t.load_credentials(&config);
        let report = t.load_algorithm_report(&config);
        let jobs = t.load_jobs();
        let projects = t.load_projects();

        TelemetrySnapshot {
            config,
            report,
            jobs,
            projects,
            credentials,
            ffmpeg_version,
        }
    }

    pub fn save_config(&self, config: AppConfig) -> Result<AppConfig, AppBoundaryError> {
        self.ports.telemetry().save_config(config)
    }

    pub fn import_project(
        &self,
        path: &std::path::Path,
        cfg: &AppConfig,
    ) -> Result<(ProjectImport, SeoPackage), AppBoundaryError> {
        let project = self.ports.importer().import_project(path, cfg)?;
        let seo = self.ports.seo().generate_seo_package(&project, cfg);
        Ok((project, seo))
    }

    pub fn prepare_saved_project(
        &self,
        project: ProjectImport,
        cfg: &AppConfig,
    ) -> (ProjectImport, SeoPackage) {
        let seo = self.ports.seo().generate_seo_package(&project, cfg);
        (project, seo)
    }

    pub fn load_demo_project(
        &self,
        cfg: &AppConfig,
    ) -> Result<(ProjectImport, SeoPackage), AppBoundaryError> {
        let demo_path = self.ports.importer().generate_demo_video(&cfg.ffmpeg_bin)?;
        let project = self.ports.importer().import_project(&demo_path, cfg)?;
        let seo = self.ports.seo().generate_seo_package(&project, cfg);
        Ok((project, seo))
    }

    pub fn render_vertical_clip(
        &self,
        cfg: &AppConfig,
        request: RenderRequest<Validated>,
    ) -> Result<ClipResult, AppBoundaryError> {
        let out_dir = kanalcast_temp_dir().join("kanalcast_iced_renders");
        let _ = std::fs::create_dir_all(&out_dir);
        self.ports
            .renderer()
            .render_vertical_clip(cfg, request, &out_dir)
    }

    #[must_use]
    pub fn pick_video_file(&self) -> Option<PathBuf> {
        self.ports.dialog().pick_video_file()
    }

    #[must_use]
    pub fn pick_project_folder(&self) -> Option<PathBuf> {
        self.ports.dialog().pick_project_folder()
    }

    pub fn decode_single_frame(
        &self,
        ffmpeg_bin: &str,
        path: PathBuf,
        pos: PlaybackPosition,
        dims: VideoDimensions,
    ) {
        self.ports
            .decoder()
            .decode_single_frame(ffmpeg_bin, path, pos, dims);
    }

    pub fn start_playback(
        &self,
        ffmpeg_bin: &str,
        path: PathBuf,
        start: PlaybackPosition,
        dims: VideoDimensions,
        fps: u32,
    ) {
        self.ports
            .decoder()
            .start_playback(ffmpeg_bin, path, start, dims, fps);
    }

    pub fn stop_playback(&self) {
        self.ports.decoder().stop();
    }

    pub fn clear_cached_frames(&self) {
        self.ports.decoder().clear_latest();
    }

    #[must_use]
    pub fn poll_latest_frame(&self, after_seq: FrameSequence) -> Option<FrameBuffer> {
        self.ports.decoder().take_latest_frame(after_seq)
    }
}
