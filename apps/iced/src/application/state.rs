use super::ports::SeoAnalysisPort;
use crate::domain::{
    ClipBuilderMode, ClipRange, DomainError, Draft, FrameBuffer, Locale, NavTab,
    OperationFeedback, PanOffset, PlatformTarget, PlaybackPosition, PlaybackStatus, RenderJob,
    SettingsSubTab, StudioToolTab, ThemeMode, Validated, VideoDimensions,
};
use kanalcast_core::config::AppConfig;
use kanalcast_core::models::{
    AlgorithmReport, ClipPreset, ClipResult, MontageSegment, PlatformCredentialStatus, ProjectImport,
    ScheduledJob, SeoPackage, TitleScore, VerticalCropMode,
};
use std::path::PathBuf;

/// Read-only snapshot of local telemetry refreshed cleanly from repository ports.
#[derive(Debug, Clone)]
pub struct TelemetrySnapshot {
    pub config: AppConfig,
    pub report: AlgorithmReport,
    pub jobs: Vec<ScheduledJob>,
    pub credentials: Vec<PlatformCredentialStatus>,
    pub ffmpeg_version: Option<String>,
}

/// Studio domain/application state isolated completely from Iced widgets.
#[derive(Debug, Clone)]
pub struct StudioModel {
    pub project: Option<ProjectImport>,
    pub seo: Option<SeoPackage>,
    pub clip_range: ClipRange,
    pub playback_pos: PlaybackPosition,
    pub playback_status: PlaybackStatus,
    pub selected_preset_id: Option<String>,
    pub crop_mode: VerticalCropMode,
    pub pan_offset: PanOffset,
    pub auto_track_face: bool,
    pub tool_tab: StudioToolTab,
    pub builder_mode: ClipBuilderMode,
    pub montage_segments: Vec<MontageSegment>,
    pub montage_crossfade: bool,
    pub platform_target: PlatformTarget,
    pub yt_title: String,
    pub title_score: Option<TitleScore>,
    pub yt_description: String,
    pub yt_tags: String,
    pub shorts_title: String,
    pub ig_caption: String,
    pub tt_caption: String,
    pub fb_title: String,
    pub th_text: String,
    pub rendered_clips: Vec<ClipResult>,
    pub feedback: OperationFeedback,
}

impl Default for StudioModel {
    fn default() -> Self {
        Self {
            project: None,
            seo: None,
            clip_range: ClipRange::clamped(0.0, 30.0, 30.0),
            playback_pos: PlaybackPosition::ZERO,
            playback_status: PlaybackStatus::Idle,
            selected_preset_id: None,
            crop_mode: VerticalCropMode::Crop,
            pan_offset: PanOffset::CENTER,
            auto_track_face: true,
            tool_tab: StudioToolTab::Clips,
            builder_mode: ClipBuilderMode::Standalone,
            montage_segments: Vec::new(),
            montage_crossfade: true,
            platform_target: PlatformTarget::YouTube,
            yt_title: String::new(),
            title_score: None,
            yt_description: String::new(),
            yt_tags: String::new(),
            shorts_title: String::new(),
            ig_caption: String::new(),
            tt_caption: String::new(),
            fb_title: String::new(),
            th_text: String::new(),
            rendered_clips: Vec::new(),
            feedback: OperationFeedback::Idle,
        }
    }
}

impl StudioModel {
    #[must_use]
    pub fn duration_sec(&self) -> f64 {
        self.project
            .as_ref()
            .and_then(|p| p.probe.as_ref())
            .map(|pb| pb.duration_sec.max(1.0))
            .unwrap_or(10.0)
    }

    #[must_use]
    pub fn source_dimensions(&self) -> (u32, u32) {
        self.project
            .as_ref()
            .and_then(|p| p.probe.as_ref())
            .map(|pb| (pb.width.max(2), pb.height.max(2)))
            .unwrap_or((1280, 720))
    }

    #[must_use]
    pub fn preview_dimensions(&self) -> VideoDimensions {
        let (src_w, src_h) = self.source_dimensions();
        VideoDimensions::from_source_scaled(src_w, src_h, 640, 360)
    }

    #[must_use]
    pub fn active_video_path(&self) -> Option<PathBuf> {
        let proj = self.project.as_ref()?;
        proj.master_video_path
            .as_deref()
            .or(proj.share_video_path.as_deref())
            .map(PathBuf::from)
    }

    pub fn apply_imported_project(
        &mut self,
        imported: ProjectImport,
        pkg: SeoPackage,
        seo: &impl SeoAnalysisPort,
    ) {
        let duration = imported
            .probe
            .as_ref()
            .map(|p| p.duration_sec.max(1.0))
            .unwrap_or(30.0);

        let (start, end, preset_id, mode, pan) =
            if let Some(first) = imported.recommended_clips.first() {
                (
                    first.start_sec,
                    first.end_sec,
                    Some(first.id.clone()),
                    first.crop_mode,
                    PanOffset::clamped(first.crop_x_offset),
                )
            } else {
                (
                    0.0,
                    duration.min(30.0),
                    None,
                    VerticalCropMode::Crop,
                    PanOffset::CENTER,
                )
            };

        let range = ClipRange::clamped(start, end, duration);
        self.clip_range = range;
        self.playback_pos = PlaybackPosition::clamped(range.start_sec(), duration);
        self.playback_status = PlaybackStatus::Paused;
        self.selected_preset_id = preset_id;
        self.crop_mode = mode;
        self.pan_offset = pan;

        self.montage_segments = imported
            .recommended_clips
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, c)| MontageSegment {
                start_sec: c.start_sec,
                end_sec: c.end_sec,
                role: format!("Scene {}", i + 1),
                note: c.label.clone(),
            })
            .collect();

        let title = pkg.primary_title.clone();
        self.yt_description = pkg.youtube_description.clone();
        self.yt_tags = pkg.youtube_tags.join(", ");
        self.shorts_title = format!("{} #Shorts", pkg.primary_title);
        self.ig_caption = pkg.instagram_caption.clone();
        self.tt_caption = pkg.tiktok_caption.clone();
        self.fb_title = pkg.facebook_caption.clone();
        self.th_text = pkg.threads_post.clone();
        self.set_yt_title(title, seo);

        self.seo = Some(pkg);
        self.project = Some(imported);
    }

    pub fn set_yt_title(&mut self, next_title: String, seo: &impl SeoAnalysisPort) {
        let audit = if next_title.trim().is_empty() {
            None
        } else {
            Some(seo.score_title(&next_title))
        };
        self.yt_title = next_title;
        self.title_score = audit;
    }

    pub fn build_render_draft(&self) -> Result<RenderJob<Draft>, DomainError> {
        let path = self.active_video_path().ok_or(DomainError::NoActiveProject)?;
        Ok(RenderJob::new(
            path,
            self.selected_preset_id
                .clone()
                .unwrap_or_else(|| "iced-custom".to_string()),
            self.clip_range,
            self.crop_mode,
            self.pan_offset,
            self.auto_track_face,
            self.builder_mode,
            self.montage_segments.clone(),
            self.montage_crossfade,
        ))
    }
}

/// Complete Elm MVU application state separated from Iced rendering concerns.
#[derive(Debug, Clone)]
pub struct AppModel {
    pub telemetry: TelemetrySnapshot,
    pub theme_mode: ThemeMode,
    pub locale: Locale,
    pub active_tab: NavTab,
    pub settings_subtab: SettingsSubTab,
    pub studio: StudioModel,
    pub current_frame: Option<FrameBuffer>,
}

impl AppModel {
    #[must_use]
    pub fn from_bootstrap(
        telemetry: TelemetrySnapshot,
        initial_project: Option<(ProjectImport, SeoPackage)>,
        seo: &impl SeoAnalysisPort,
    ) -> Self {
        let locale = if telemetry.config.ui_language.eq_ignore_ascii_case("en") {
            Locale::En
        } else {
            Locale::Id
        };
        let mut studio = StudioModel::default();
        if let Some((proj, pkg)) = initial_project {
            studio.apply_imported_project(proj, pkg, seo);
        }
        Self {
            telemetry,
            theme_mode: ThemeMode::Dark,
            locale,
            active_tab: NavTab::Studio,
            settings_subtab: SettingsSubTab::Accounts,
            studio,
            current_frame: None,
        }
    }
}

/// Domain-level commands processed by the pure Elm reducer.
#[derive(Debug, Clone)]
pub enum AppCommand {
    SelectNavTab(NavTab),
    SelectSettingsSubTab(SettingsSubTab),
    ToggleTheme,
    ToggleLocale,
    SelectToolTab(StudioToolTab),
    SelectBuilderMode(ClipBuilderMode),
    ToggleMontageCrossfade,
    SelectPlatformTarget(PlatformTarget),
    SelectCropMode(VerticalCropMode),
    SetPanOffset(f32),
    ToggleAutoTrack,
    SetInPointToCurrent,
    SetOutPointToCurrent,
    SelectPreset(Box<ClipPreset>),
    JumpToChapter(f64),
    UpdateYoutubeTitle(String),
    TogglePlayback,
    StepPlaybackBy(f64),
    ScrubTimelinePermille(f32),
    FrameDecoded(FrameBuffer),
    RequestPickVideo,
    RequestPickFolder,
    RequestImportPath(PathBuf),
    RequestLoadDemo,
    RequestRenderVerticalClip,
    RequestRefreshTelemetry,
    ProjectImported {
        project: Box<ProjectImport>,
        seo: Box<SeoPackage>,
        banner: String,
    },
    ProjectImportFailed(DomainError),
    ClipRendered(Box<ClipResult>),
    ClipRenderFailed(DomainError),
    TelemetryReloaded(Box<TelemetrySnapshot>),
}

/// Side-effect descriptors returned by the pure reducer and interpreted by `AppUseCases` / Iced `Task`.
#[derive(Debug, Clone)]
pub enum AppEffect {
    DecodeSingleFrame {
        ffmpeg_bin: String,
        path: PathBuf,
        pos: PlaybackPosition,
        dims: VideoDimensions,
    },
    StartPlaybackStream {
        ffmpeg_bin: String,
        path: PathBuf,
        start: PlaybackPosition,
        dims: VideoDimensions,
        fps: u32,
    },
    StopPlaybackStream,
    ClearCachedFrames,
    OpenVideoFileDialog,
    OpenFolderDialog,
    ImportProject {
        path: PathBuf,
        cfg: AppConfig,
    },
    LoadDemoVideo {
        cfg: AppConfig,
    },
    RenderVerticalClip {
        cfg: AppConfig,
        job: RenderJob<Validated>,
    },
    RefreshTelemetry,
}

fn seek_effect_for_studio(studio: &StudioModel, ffmpeg_bin: &str) -> Option<AppEffect> {
    let path = studio.active_video_path()?;
    let dims = studio.preview_dimensions();
    if studio.playback_status.is_playing() {
        Some(AppEffect::StartPlaybackStream {
            ffmpeg_bin: ffmpeg_bin.to_string(),
            path,
            start: studio.playback_pos,
            dims,
            fps: 24,
        })
    } else {
        Some(AppEffect::DecodeSingleFrame {
            ffmpeg_bin: ffmpeg_bin.to_string(),
            path,
            pos: studio.playback_pos,
            dims,
        })
    }
}

/// Pure Elm state reducer producing deterministic state updates and explicit side-effect commands.
#[must_use]
pub fn reduce(model: &mut AppModel, cmd: AppCommand, seo: &impl SeoAnalysisPort) -> Vec<AppEffect> {
    let mut effects = Vec::new();
    let ffmpeg_bin = model.telemetry.config.ffmpeg_bin.clone();

    match cmd {
        AppCommand::SelectNavTab(tab) => {
            model.active_tab = tab;
        }
        AppCommand::SelectSettingsSubTab(subtab) => {
            model.settings_subtab = subtab;
        }
        AppCommand::ToggleTheme => {
            model.theme_mode = model.theme_mode.toggle();
        }
        AppCommand::ToggleLocale => {
            model.locale = model.locale.toggle();
            model.telemetry.config.ui_language = model.locale.label().to_ascii_lowercase();
        }
        AppCommand::SelectToolTab(tab) => {
            model.studio.tool_tab = tab;
        }
        AppCommand::SelectBuilderMode(mode) => {
            model.studio.builder_mode = mode;
        }
        AppCommand::ToggleMontageCrossfade => {
            model.studio.montage_crossfade = !model.studio.montage_crossfade;
        }
        AppCommand::SelectPlatformTarget(target) => {
            model.studio.platform_target = target;
        }
        AppCommand::SelectCropMode(mode) => {
            model.studio.crop_mode = mode;
        }
        AppCommand::SetPanOffset(raw) => {
            model.studio.pan_offset = PanOffset::clamped(raw);
        }
        AppCommand::ToggleAutoTrack => {
            model.studio.auto_track_face = !model.studio.auto_track_face;
            if model.studio.auto_track_face {
                model.studio.crop_mode = VerticalCropMode::Crop;
            }
        }
        AppCommand::SetInPointToCurrent => {
            let max_dur = model.studio.duration_sec();
            model.studio.clip_range = ClipRange::clamped(
                model.studio.playback_pos.seconds(),
                model.studio.clip_range.end_sec(),
                max_dur,
            );
        }
        AppCommand::SetOutPointToCurrent => {
            let max_dur = model.studio.duration_sec();
            let start = model.studio.clip_range.start_sec();
            let candidate_end = model.studio.playback_pos.seconds().max(start + 1.0);
            model.studio.clip_range = ClipRange::clamped(start, candidate_end, max_dur);
        }
        AppCommand::SelectPreset(preset) => {
            let max_dur = model.studio.duration_sec();
            let range = ClipRange::clamped(preset.start_sec, preset.end_sec, max_dur);
            model.studio.selected_preset_id = Some(preset.id);
            model.studio.clip_range = range;
            model.studio.crop_mode = preset.crop_mode;
            model.studio.pan_offset = PanOffset::clamped(preset.crop_x_offset);
            model.studio.playback_pos = PlaybackPosition::clamped(range.start_sec(), max_dur);
            if let Some(fx) = seek_effect_for_studio(&model.studio, &ffmpeg_bin) {
                effects.push(fx);
            }
        }
        AppCommand::JumpToChapter(start_sec) => {
            let max_dur = model.studio.duration_sec();
            model.studio.playback_pos = PlaybackPosition::clamped(start_sec, max_dur);
            if let Some(fx) = seek_effect_for_studio(&model.studio, &ffmpeg_bin) {
                effects.push(fx);
            }
        }
        AppCommand::UpdateYoutubeTitle(next) => {
            model.studio.set_yt_title(next, seo);
        }
        AppCommand::TogglePlayback => {
            let Some(path) = model.studio.active_video_path() else {
                model.studio.feedback = OperationFeedback::Error(
                    DomainError::NoActiveProject.to_string(),
                );
                return effects;
            };
            let dur = model.studio.duration_sec();
            if model.studio.playback_status.is_playing() {
                model.studio.playback_status = PlaybackStatus::Paused;
                effects.push(AppEffect::StopPlaybackStream);
            } else {
                if model.studio.playback_pos.seconds() >= dur - 0.2 {
                    model.studio.playback_pos =
                        PlaybackPosition::clamped(model.studio.clip_range.start_sec(), dur);
                }
                model.studio.playback_status = PlaybackStatus::Playing;
                effects.push(AppEffect::StartPlaybackStream {
                    ffmpeg_bin,
                    path,
                    start: model.studio.playback_pos,
                    dims: model.studio.preview_dimensions(),
                    fps: 24,
                });
            }
        }
        AppCommand::StepPlaybackBy(delta_sec) => {
            let dur = model.studio.duration_sec();
            model.studio.playback_pos = model.studio.playback_pos.step_by(delta_sec, dur);
            if let Some(fx) = seek_effect_for_studio(&model.studio, &ffmpeg_bin) {
                effects.push(fx);
            }
        }
        AppCommand::ScrubTimelinePermille(permille) => {
            let dur = model.studio.duration_sec();
            model.studio.playback_pos = PlaybackPosition::from_permille(permille, dur);
            if let Some(fx) = seek_effect_for_studio(&model.studio, &ffmpeg_bin) {
                effects.push(fx);
            }
        }
        AppCommand::FrameDecoded(frame) => {
            let should_accept = model
                .current_frame
                .as_ref()
                .map(|cur| frame.seq.is_newer_than(cur.seq))
                .unwrap_or(true);
            if should_accept {
                if model.studio.playback_status.is_playing() {
                    let dur = model.studio.duration_sec();
                    model.studio.playback_pos =
                        PlaybackPosition::clamped(frame.timestamp.seconds(), dur);
                }
                model.current_frame = Some(frame);
            }
        }
        AppCommand::RequestPickVideo => {
            effects.push(AppEffect::OpenVideoFileDialog);
        }
        AppCommand::RequestPickFolder => {
            effects.push(AppEffect::OpenFolderDialog);
        }
        AppCommand::RequestImportPath(path) => {
            model.studio.playback_status = PlaybackStatus::Paused;
            model.studio.feedback =
                OperationFeedback::Busy(format!("Loading {}...", path.display()));
            effects.push(AppEffect::StopPlaybackStream);
            effects.push(AppEffect::ImportProject {
                path,
                cfg: model.telemetry.config.clone(),
            });
        }
        AppCommand::RequestLoadDemo => {
            model.studio.playback_status = PlaybackStatus::Paused;
            model.studio.feedback = OperationFeedback::Busy(
                "Generating 1280x720 demo MP4 via FFmpeg...".to_string(),
            );
            effects.push(AppEffect::StopPlaybackStream);
            effects.push(AppEffect::LoadDemoVideo {
                cfg: model.telemetry.config.clone(),
            });
        }
        AppCommand::RequestRenderVerticalClip => {
            match model.studio.build_render_draft().and_then(|d| d.validate()) {
                Ok(validated_job) => {
                    model.studio.feedback = OperationFeedback::Busy(
                        "Rendering 9:16 clip via FFmpeg (kanalcast-core)...".to_string(),
                    );
                    effects.push(AppEffect::RenderVerticalClip {
                        cfg: model.telemetry.config.clone(),
                        job: validated_job,
                    });
                }
                Err(err) => {
                    model.studio.feedback = OperationFeedback::Error(err.to_string());
                }
            }
        }
        AppCommand::RequestRefreshTelemetry => {
            effects.push(AppEffect::RefreshTelemetry);
        }
        AppCommand::ProjectImported {
            project,
            seo: pkg,
            banner,
        } => {
            model.studio.apply_imported_project(*project, *pkg, seo);
            model.studio.feedback = OperationFeedback::Success(banner);
            model.current_frame = None;
            effects.push(AppEffect::ClearCachedFrames);
            if let Some(fx) = seek_effect_for_studio(&model.studio, &ffmpeg_bin) {
                effects.push(fx);
            }
        }
        AppCommand::ProjectImportFailed(err) => {
            model.studio.feedback = OperationFeedback::Error(err.to_string());
        }
        AppCommand::ClipRendered(clip) => {
            let msg = format!(
                "Rendered 9:16 clip ({}x{}, {:.1}s) -> {}",
                clip.width, clip.height, clip.duration_sec, clip.output_path
            );
            model.studio.rendered_clips.insert(0, *clip);
            model.studio.feedback = OperationFeedback::Success(msg);
        }
        AppCommand::ClipRenderFailed(err) => {
            model.studio.feedback = OperationFeedback::Error(err.to_string());
        }
        AppCommand::TelemetryReloaded(snapshot) => {
            model.telemetry = *snapshot;
        }
    }

    effects
}
