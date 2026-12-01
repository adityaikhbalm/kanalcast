use super::ports::SeoAnalysisPort;
use crate::domain::{
    AppBoundaryError, CalendarStatusFilter, ClipBuilderMode, ClipRange, DashboardDataMode, Draft,
    FrameBuffer, Locale, NavTab, OperationFeedback, PanOffset, PlatformFilter, PlatformTarget,
    PlaybackPosition, PlaybackStatus, RenderRequest, SettingsSubTab, StageViewMode, StudioToolTab,
    SubtitlePreset, ThemeMode, Validated, VideoDimensions,
};
use kanalcast_core::config::AppConfig;
use kanalcast_core::models::{
    AlgorithmReport, ClipPreset, ClipResult, MontageSegment, PlatformCredentialStatus,
    ProjectImport, ScheduledJob, SeoPackage, TitleScore, VerticalCropMode,
};
use std::path::PathBuf;

/// Read-only snapshot of local telemetry refreshed cleanly from repository ports.
#[derive(Debug, Clone)]
pub struct TelemetrySnapshot {
    pub config: AppConfig,
    pub report: AlgorithmReport,
    pub jobs: Vec<ScheduledJob>,
    pub projects: Vec<ProjectImport>,
    pub credentials: Vec<PlatformCredentialStatus>,
    pub ffmpeg_version: Option<String>,
}

/// Editable configuration draft for the Settings view before explicit validated save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsDraft {
    pub timezone: String,
    pub ui_language: String,
    pub trend_default_region: String,
    pub tiktok_post_mode: String,
    pub vision_subject_mode: String,
    pub vision_model_tier: String,
    pub auto_whisper_on_import: bool,
    pub youtube_default_category_id: String,
    pub brand_default_tags: String,
    pub dirty: bool,
}

impl SettingsDraft {
    #[must_use]
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            timezone: cfg.timezone.clone(),
            ui_language: cfg.ui_language.clone(),
            trend_default_region: cfg.trend_default_region.clone(),
            tiktok_post_mode: cfg.tiktok_post_mode.clone(),
            vision_subject_mode: cfg.vision_subject_mode.clone(),
            vision_model_tier: cfg.vision_model_tier.clone(),
            auto_whisper_on_import: cfg.auto_whisper_on_import,
            youtube_default_category_id: cfg.youtube_default_category_id.clone(),
            brand_default_tags: cfg.brand_default_tags.clone(),
            dirty: false,
        }
    }

    #[must_use]
    pub fn apply_to(&self, base: &AppConfig) -> AppConfig {
        let mut next = base.clone();
        next.timezone = self.timezone.clone();
        next.ui_language = self.ui_language.clone();
        next.trend_default_region = self.trend_default_region.clone();
        next.tiktok_post_mode = self.tiktok_post_mode.clone();
        next.vision_subject_mode = self.vision_subject_mode.clone();
        next.vision_model_tier = self.vision_model_tier.clone();
        next.auto_whisper_on_import = self.auto_whisper_on_import;
        next.youtube_default_category_id = self.youtube_default_category_id.clone();
        next.brand_default_tags = self.brand_default_tags.clone();
        next
    }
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
    pub stage_view_mode: StageViewMode,
    pub crop_mode: VerticalCropMode,
    pub pan_offset: PanOffset,
    pub auto_track_face: bool,
    pub vision_subject_mode: String,
    pub vision_model_tier: String,
    pub burn_subtitles: bool,
    pub subtitle_preset: SubtitlePreset,
    pub remove_silence: bool,
    pub voice_enhance: bool,
    pub tiktok_post_mode: String,
    pub fb_as_reel: bool,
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
            stage_view_mode: StageViewMode::Source16x9,
            crop_mode: VerticalCropMode::Crop,
            pan_offset: PanOffset::CENTER,
            auto_track_face: true,
            vision_subject_mode: "auto".to_string(),
            vision_model_tier: "light".to_string(),
            burn_subtitles: true,
            subtitle_preset: SubtitlePreset::Cobalt,
            remove_silence: false,
            voice_enhance: true,
            tiktok_post_mode: "UPLOAD".to_string(),
            fb_as_reel: true,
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

    pub fn add_current_range_to_montage(&mut self) {
        if self.clip_range.duration_sec() <= 0.5 {
            return;
        }
        let s = (self.clip_range.start_sec() * 10.0).round() / 10.0;
        let e = (self.clip_range.end_sec() * 10.0).round() / 10.0;
        let idx = self.montage_segments.len() + 1;
        let s_lbl = PlaybackPosition::clamped(s, self.duration_sec()).format_mm_ss();
        let e_lbl = PlaybackPosition::clamped(e, self.duration_sec()).format_mm_ss();
        self.montage_segments.push(MontageSegment {
            start_sec: s,
            end_sec: e,
            role: format!("Scene {idx}"),
            note: format!("{s_lbl} - {e_lbl}"),
        });
    }

    pub fn move_montage_segment(&mut self, index: usize, up: bool) {
        if up {
            if index > 0 && index < self.montage_segments.len() {
                self.montage_segments.swap(index, index - 1);
            }
        } else if index + 1 < self.montage_segments.len() {
            self.montage_segments.swap(index, index + 1);
        }
    }

    pub fn remove_montage_segment(&mut self, index: usize) {
        if index < self.montage_segments.len() {
            self.montage_segments.remove(index);
        }
    }

    pub fn build_render_draft(&self) -> Result<RenderRequest<Draft>, AppBoundaryError> {
        let path = self
            .active_video_path()
            .ok_or(AppBoundaryError::NoActiveProject)?;
        let req = RenderRequest::new(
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
        )
        .with_label("Iced 9:16 Klip")
        .with_subtitle_and_dsp(
            self.burn_subtitles,
            self.subtitle_preset.as_str(),
            self.remove_silence,
            self.voice_enhance,
        )
        .with_vision(
            Some(self.vision_subject_mode.clone()),
            Some(self.vision_model_tier.clone()),
        );
        Ok(req)
    }
}

/// Complete Elm MVU application state separated from Iced rendering concerns.
#[derive(Debug, Clone)]
pub struct AppModel {
    pub sidebar_collapsed: bool,
    pub telemetry: TelemetrySnapshot,
    pub theme_mode: ThemeMode,
    pub locale: Locale,
    pub active_tab: NavTab,
    pub settings_subtab: SettingsSubTab,
    pub settings_draft: SettingsDraft,
    pub settings_feedback: OperationFeedback,
    pub dashboard_data_mode: DashboardDataMode,
    pub dashboard_platform: PlatformFilter,
    pub trend_region: String,
    pub calendar_filter: CalendarStatusFilter,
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
        let has_account_data = !telemetry.report.best_slots.is_empty()
            || telemetry
                .report
                .heatmap_wib
                .iter()
                .any(|row| row.iter().any(|&v| v > 0.0));
        let dashboard_data_mode = if has_account_data {
            DashboardDataMode::Account
        } else {
            DashboardDataMode::Industry
        };

        let mut studio = StudioModel {
            vision_subject_mode: telemetry.config.vision_subject_mode.clone(),
            vision_model_tier: telemetry.config.vision_model_tier.clone(),
            tiktok_post_mode: telemetry.config.tiktok_post_mode.clone(),
            ..StudioModel::default()
        };
        if let Some((proj, pkg)) = initial_project {
            studio.apply_imported_project(proj, pkg, seo);
        }

        let settings_draft = SettingsDraft::from_config(&telemetry.config);
        let trend_region = telemetry.config.trend_default_region.clone();

        Self {
            sidebar_collapsed: false,
            telemetry,
            theme_mode: ThemeMode::Dark,
            locale,
            active_tab: NavTab::Studio,
            settings_subtab: SettingsSubTab::Accounts,
            settings_draft,
            settings_feedback: OperationFeedback::Idle,
            dashboard_data_mode,
            dashboard_platform: PlatformFilter::All,
            trend_region,
            calendar_filter: CalendarStatusFilter::All,
            studio,
            current_frame: None,
        }
    }
}

/// Domain-level commands processed by the pure Elm reducer.
#[derive(Debug, Clone)]
pub enum AppCommand {
    ToggleSidebarCollapsed,
    SelectNavTab(NavTab),
    SelectSettingsSubTab(SettingsSubTab),
    ToggleTheme,
    ToggleLocale,
    SelectDashboardDataMode(DashboardDataMode),
    SelectDashboardPlatform(PlatformFilter),
    UseBestSlotInStudio(String),
    SelectTrendRegion(String),
    SelectCalendarFilter(CalendarStatusFilter),
    SelectStageViewMode(StageViewMode),
    SelectToolTab(StudioToolTab),
    SelectBuilderMode(ClipBuilderMode),
    ToggleMontageCrossfade,
    AddCurrentRangeToMontage,
    MoveMontageSegment {
        index: usize,
        up: bool,
    },
    RemoveMontageSegment(usize),
    SelectPlatformTarget(PlatformTarget),
    SelectCropMode(VerticalCropMode),
    SetPanOffset(f32),
    ToggleAutoTrack,
    SelectVisionSubjectMode(String),
    SelectVisionModelTier(String),
    ToggleBurnSubtitles,
    SelectSubtitlePreset(SubtitlePreset),
    ToggleRemoveSilence,
    ToggleVoiceEnhance,
    ToggleTikTokPostMode,
    ToggleFacebookReel,
    SetInPointToCurrent,
    SetOutPointToCurrent,
    SelectPreset(Box<ClipPreset>),
    JumpToChapter(f64),
    UpdateYoutubeTitle(String),
    UpdatePlatformCaption {
        target: PlatformTarget,
        value: String,
    },
    TogglePlayback,
    StepPlaybackBy(f64),
    ScrubTimelinePermille(f32),
    FrameDecoded(FrameBuffer),
    RequestPickVideo,
    RequestPickFolder,
    RequestImportPath(PathBuf),
    RequestSwitchSavedProject(Box<ProjectImport>),
    RequestLoadDemo,
    RequestRenderVerticalClip,
    RequestRefreshTelemetry,
    UpdateSettingsTimezone(String),
    UpdateSettingsBrandTags(String),
    SelectSettingsTrendRegion(String),
    SelectSettingsVisionMode(String),
    SelectSettingsVisionTier(String),
    ToggleSettingsAutoWhisper,
    ToggleSettingsTikTokMode,
    RequestSaveSettings,
    ProjectImported {
        project: Box<ProjectImport>,
        seo: Box<SeoPackage>,
        banner: String,
    },
    ProjectImportFailed(AppBoundaryError),
    ClipRendered(Box<ClipResult>),
    ClipRenderFailed(AppBoundaryError),
    TelemetryReloaded(Box<TelemetrySnapshot>),
    ConfigSaved(Result<Box<AppConfig>, AppBoundaryError>),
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
        cfg: Box<AppConfig>,
    },
    PrepareSavedProject {
        project: Box<ProjectImport>,
        cfg: Box<AppConfig>,
    },
    LoadDemoVideo {
        cfg: Box<AppConfig>,
    },
    RenderVerticalClip {
        cfg: Box<AppConfig>,
        job: Box<RenderRequest<Validated>>,
    },
    SaveConfig(Box<AppConfig>),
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
        AppCommand::ToggleSidebarCollapsed => {
            model.sidebar_collapsed = !model.sidebar_collapsed;
        }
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
            let lang = model.locale.label().to_ascii_lowercase();
            model.telemetry.config.ui_language = lang.clone();
            model.settings_draft.ui_language = lang;
            model.settings_draft.dirty = true;
        }
        AppCommand::SelectDashboardDataMode(mode) => {
            model.dashboard_data_mode = mode;
        }
        AppCommand::SelectDashboardPlatform(pf) => {
            model.dashboard_platform = pf;
        }
        AppCommand::UseBestSlotInStudio(label) => {
            model.active_tab = NavTab::Studio;
            model.studio.feedback = OperationFeedback::Success(label);
        }
        AppCommand::SelectTrendRegion(region) => {
            model.trend_region = region;
        }
        AppCommand::SelectCalendarFilter(filter) => {
            model.calendar_filter = filter;
        }
        AppCommand::SelectStageViewMode(view_mode) => {
            model.studio.stage_view_mode = view_mode;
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
        AppCommand::AddCurrentRangeToMontage => {
            model.studio.add_current_range_to_montage();
        }
        AppCommand::MoveMontageSegment { index, up } => {
            model.studio.move_montage_segment(index, up);
        }
        AppCommand::RemoveMontageSegment(index) => {
            model.studio.remove_montage_segment(index);
        }
        AppCommand::SelectPlatformTarget(target) => {
            model.studio.platform_target = target;
        }
        AppCommand::SelectCropMode(mode) => {
            model.studio.crop_mode = mode;
            if mode != VerticalCropMode::Crop {
                model.studio.auto_track_face = false;
            }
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
        AppCommand::SelectVisionSubjectMode(mode) => {
            model.studio.vision_subject_mode = mode;
        }
        AppCommand::SelectVisionModelTier(tier) => {
            model.studio.vision_model_tier = tier;
        }
        AppCommand::ToggleBurnSubtitles => {
            model.studio.burn_subtitles = !model.studio.burn_subtitles;
        }
        AppCommand::SelectSubtitlePreset(preset) => {
            model.studio.subtitle_preset = preset;
        }
        AppCommand::ToggleRemoveSilence => {
            model.studio.remove_silence = !model.studio.remove_silence;
        }
        AppCommand::ToggleVoiceEnhance => {
            model.studio.voice_enhance = !model.studio.voice_enhance;
        }
        AppCommand::ToggleTikTokPostMode => {
            model.studio.tiktok_post_mode = if model.studio.tiktok_post_mode == "DIRECT_POST" {
                "UPLOAD".to_string()
            } else {
                "DIRECT_POST".to_string()
            };
        }
        AppCommand::ToggleFacebookReel => {
            model.studio.fb_as_reel = !model.studio.fb_as_reel;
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
            model.studio.auto_track_face = preset.auto_track_face || model.studio.auto_track_face;
            model.studio.crop_mode = if model.studio.auto_track_face {
                VerticalCropMode::Crop
            } else {
                preset.crop_mode
            };
            model.studio.pan_offset = PanOffset::clamped(preset.crop_x_offset);
            model.studio.burn_subtitles = preset.burn_subtitles;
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
        AppCommand::UpdatePlatformCaption { target, value } => match target {
            PlatformTarget::YouTube => model.studio.set_yt_title(value, seo),
            PlatformTarget::YouTubeShorts => model.studio.shorts_title = value,
            PlatformTarget::Instagram => model.studio.ig_caption = value,
            PlatformTarget::TikTok => model.studio.tt_caption = value,
            PlatformTarget::Facebook => model.studio.fb_title = value,
            PlatformTarget::Threads => model.studio.th_text = value,
        },
        AppCommand::TogglePlayback => {
            let Some(path) = model.studio.active_video_path() else {
                model.studio.feedback =
                    OperationFeedback::Error(AppBoundaryError::NoActiveProject.to_string());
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
                cfg: Box::new(model.telemetry.config.clone()),
            });
        }
        AppCommand::RequestSwitchSavedProject(project) => {
            model.studio.playback_status = PlaybackStatus::Paused;
            model.studio.feedback =
                OperationFeedback::Busy(format!("Switching to {}...", project.name));
            effects.push(AppEffect::StopPlaybackStream);
            effects.push(AppEffect::PrepareSavedProject {
                project,
                cfg: Box::new(model.telemetry.config.clone()),
            });
        }
        AppCommand::RequestLoadDemo => {
            model.studio.playback_status = PlaybackStatus::Paused;
            model.studio.feedback = OperationFeedback::Busy(
                "Generating 1280x720 demo MP4 via FFmpeg...".to_string(),
            );
            effects.push(AppEffect::StopPlaybackStream);
            effects.push(AppEffect::LoadDemoVideo {
                cfg: Box::new(model.telemetry.config.clone()),
            });
        }
        AppCommand::RequestRenderVerticalClip => {
            match model
                .studio
                .build_render_draft()
                .and_then(|d| d.validate().map_err(AppBoundaryError::from))
            {
                Ok(validated_job) => {
                    model.studio.feedback = OperationFeedback::Busy(
                        "Rendering 9:16 clip via FFmpeg (kanalcast-core)...".to_string(),
                    );
                    effects.push(AppEffect::RenderVerticalClip {
                        cfg: Box::new(model.telemetry.config.clone()),
                        job: Box::new(validated_job),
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
        AppCommand::UpdateSettingsTimezone(tz) => {
            model.settings_draft.timezone = tz;
            model.settings_draft.dirty = true;
            model.settings_feedback = OperationFeedback::Idle;
        }
        AppCommand::UpdateSettingsBrandTags(tags) => {
            model.settings_draft.brand_default_tags = tags;
            model.settings_draft.dirty = true;
            model.settings_feedback = OperationFeedback::Idle;
        }
        AppCommand::SelectSettingsTrendRegion(region) => {
            model.settings_draft.trend_default_region = region;
            model.settings_draft.dirty = true;
            model.settings_feedback = OperationFeedback::Idle;
        }
        AppCommand::SelectSettingsVisionMode(mode) => {
            model.settings_draft.vision_subject_mode = mode;
            model.settings_draft.dirty = true;
            model.settings_feedback = OperationFeedback::Idle;
        }
        AppCommand::SelectSettingsVisionTier(tier) => {
            model.settings_draft.vision_model_tier = tier;
            model.settings_draft.dirty = true;
            model.settings_feedback = OperationFeedback::Idle;
        }
        AppCommand::ToggleSettingsAutoWhisper => {
            model.settings_draft.auto_whisper_on_import =
                !model.settings_draft.auto_whisper_on_import;
            model.settings_draft.dirty = true;
            model.settings_feedback = OperationFeedback::Idle;
        }
        AppCommand::ToggleSettingsTikTokMode => {
            model.settings_draft.tiktok_post_mode =
                if model.settings_draft.tiktok_post_mode == "DIRECT_POST" {
                    "UPLOAD".to_string()
                } else {
                    "DIRECT_POST".to_string()
                };
            model.settings_draft.dirty = true;
            model.settings_feedback = OperationFeedback::Idle;
        }
        AppCommand::RequestSaveSettings => {
            let next_cfg = model.settings_draft.apply_to(&model.telemetry.config);
            model.settings_feedback = OperationFeedback::Busy(if model.locale == Locale::En {
                "Saving settings...".to_string()
            } else {
                "Menyimpan pengaturan...".to_string()
            });
            effects.push(AppEffect::SaveConfig(Box::new(next_cfg)));
        }
        AppCommand::ProjectImported {
            project,
            seo: pkg,
            banner,
        } => {
            let proj_id = project.id.clone();
            if let Some(existing) = model
                .telemetry
                .projects
                .iter_mut()
                .find(|p| p.id == proj_id)
            {
                *existing = (*project).clone();
            } else {
                model.telemetry.projects.insert(0, (*project).clone());
            }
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
            model.settings_draft = SettingsDraft::from_config(&snapshot.config);
            model.trend_region = snapshot.config.trend_default_region.clone();
            model.telemetry = *snapshot;
        }
        AppCommand::ConfigSaved(res) => match res {
            Ok(saved) => {
                model.telemetry.config = *saved.clone();
                model.settings_draft = SettingsDraft::from_config(&saved);
                model.trend_region = saved.trend_default_region.clone();
                model.studio.vision_subject_mode = saved.vision_subject_mode.clone();
                model.studio.vision_model_tier = saved.vision_model_tier.clone();
                model.studio.tiktok_post_mode = saved.tiktok_post_mode.clone();
                model.settings_feedback = OperationFeedback::Success(if model.locale == Locale::En {
                    "Settings validated and saved to config.toml.".to_string()
                } else {
                    "Pengaturan divalidasi dan disimpan ke config.toml.".to_string()
                });
                effects.push(AppEffect::RefreshTelemetry);
            }
            Err(err) => {
                model.settings_feedback = OperationFeedback::Error(err.to_string());
            }
        },
    }

    effects
}
