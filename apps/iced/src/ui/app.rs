use crate::application::{
    AppCommand, AppEffect, AppModel, AppUseCases, RuntimePorts, TelemetrySnapshot, reduce,
};
use crate::domain::{
    AppBoundaryError, CalendarStatusFilter, ClipBuilderMode, DashboardDataMode, FrameBuffer,
    FrameSequence, NavTab, PlatformFilter, PlatformTarget, SettingsSubTab, StageViewMode,
    StudioToolTab, SubtitlePreset,
};
use crate::ui::theme::{canvas_style, iced_theme};
use crate::ui::views::{dashboard, secondary, settings, sidebar, studio};
use iced::widget::{column, container, image, row, scrollable};
use iced::{Element, Fill, Subscription, Task, Theme};
use kanalcast_core::config::AppConfig;
use kanalcast_core::models::{ClipPreset, ClipResult, ProjectImport, SeoPackage, VerticalCropMode};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum Message {
    ToggleSidebar,
    SelectNav(NavTab),
    SelectSettingsSubTab(SettingsSubTab),
    ToggleTheme,
    ToggleLocale,
    RefreshTelemetry,
    SelectDashboardDataMode(DashboardDataMode),
    SelectDashboardPlatform(PlatformFilter),
    UseSlotInStudio(String),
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
    PanChanged(f32),
    ToggleAutoTrack,
    SelectVisionSubjectMode(String),
    SelectVisionModelTier(String),
    ToggleBurnSubtitles,
    SelectSubtitlePreset(SubtitlePreset),
    ToggleRemoveSilence,
    ToggleVoiceEnhance,
    ToggleTikTokPostMode,
    ToggleFacebookReel,
    SetInCurrent,
    SetOutCurrent,
    SelectPreset(Box<ClipPreset>),
    JumpChapter(f64),
    YoutubeTitleChanged(String),
    SelectTitleVariant(String),
    PlatformCaptionChanged {
        target: PlatformTarget,
        value: String,
    },
    TogglePlayback,
    SeekBy(f64),
    ScrubPermille(f32),
    PollVideoFrame,
    PickVideo,
    PickFolder,
    PickedPath(Option<PathBuf>),
    SwitchSavedProject(Box<ProjectImport>),
    LoadDemo,
    RenderVerticalClip,
    UpdateSettingsTimezone(String),
    UpdateSettingsBrandTags(String),
    SelectSettingsTrendRegion(String),
    SelectSettingsVisionMode(String),
    SelectSettingsVisionTier(String),
    ToggleSettingsAutoWhisper,
    ToggleSettingsTikTokMode,
    SaveSettings,
    ConfigSaved(Result<Box<AppConfig>, AppBoundaryError>),
    ProjectImported {
        project: Box<ProjectImport>,
        seo: Box<SeoPackage>,
        banner: String,
    },
    ImportFailed(AppBoundaryError),
    ClipRendered(Box<ClipResult>),
    RenderFailed(AppBoundaryError),
    TelemetryLoaded(Box<TelemetrySnapshot>),
}

/// Elm MVU Driving Adapter wired once at startup over `P: RuntimePorts` via static dispatch.
pub struct KanalCastIcedApp<P: RuntimePorts> {
    use_cases: AppUseCases<P>,
    model: AppModel,
    cached_video_handle: Option<(FrameSequence, image::Handle)>,
    awaiting_seek_frame: bool,
}

impl<P: RuntimePorts> KanalCastIcedApp<P> {
    pub fn boot(ports: Arc<P>) -> (Self, Task<Message>) {
        let use_cases = AppUseCases::new(ports);
        let (model, initial_decode) = use_cases.bootstrap();
        let awaiting_seek_frame = initial_decode.is_some();

        if let Some((ffmpeg_bin, path, pos, dims)) = initial_decode {
            use_cases.decode_single_frame(&ffmpeg_bin, path, pos, dims);
        }

        let app = Self {
            use_cases,
            model,
            cached_video_handle: None,
            awaiting_seek_frame,
        };
        (app, Task::none())
    }

    #[must_use]
    pub fn title(&self) -> String {
        format!(
            "KanalCast v{} (Iced Native - Calm Cobalt)",
            env!("CARGO_PKG_VERSION")
        )
    }

    #[must_use]
    pub fn theme(&self) -> Theme {
        iced_theme(self.model.theme_mode)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PollVideoFrame => {
                let after = self
                    .model
                    .current_frame
                    .as_ref()
                    .map(|f| f.seq)
                    .unwrap_or(FrameSequence::ZERO);

                if let Some(frame) = self.use_cases.poll_latest_frame(after) {
                    self.awaiting_seek_frame = false;
                    self.update_cached_handle(&frame);
                    let effects = reduce(
                        &mut self.model,
                        AppCommand::FrameDecoded(frame),
                        self.use_cases.seo(),
                    );
                    return self.interpret_effects(effects);
                }
                Task::none()
            }
            Message::PickedPath(Some(path)) => {
                let effects = reduce(
                    &mut self.model,
                    AppCommand::RequestImportPath(path),
                    self.use_cases.seo(),
                );
                self.interpret_effects(effects)
            }
            Message::PickedPath(None) => Task::none(),
            other => {
                let cmd = match other {
                    Message::ToggleSidebar => AppCommand::ToggleSidebarCollapsed,
                    Message::SelectNav(t) => AppCommand::SelectNavTab(t),
                    Message::SelectSettingsSubTab(st) => AppCommand::SelectSettingsSubTab(st),
                    Message::ToggleTheme => AppCommand::ToggleTheme,
                    Message::ToggleLocale => AppCommand::ToggleLocale,
                    Message::RefreshTelemetry => AppCommand::RequestRefreshTelemetry,
                    Message::SelectDashboardDataMode(m) => {
                        AppCommand::SelectDashboardDataMode(m)
                    }
                    Message::SelectDashboardPlatform(pf) => AppCommand::SelectDashboardPlatform(pf),
                    Message::UseSlotInStudio(label) => AppCommand::UseBestSlotInStudio(label),
                    Message::SelectTrendRegion(r) => AppCommand::SelectTrendRegion(r),
                    Message::SelectCalendarFilter(cf) => AppCommand::SelectCalendarFilter(cf),
                    Message::SelectStageViewMode(vm) => AppCommand::SelectStageViewMode(vm),
                    Message::SelectToolTab(t) => AppCommand::SelectToolTab(t),
                    Message::SelectBuilderMode(m) => AppCommand::SelectBuilderMode(m),
                    Message::ToggleMontageCrossfade => AppCommand::ToggleMontageCrossfade,
                    Message::AddCurrentRangeToMontage => AppCommand::AddCurrentRangeToMontage,
                    Message::MoveMontageSegment { index, up } => {
                        AppCommand::MoveMontageSegment { index, up }
                    }
                    Message::RemoveMontageSegment(idx) => AppCommand::RemoveMontageSegment(idx),
                    Message::SelectPlatformTarget(pt) => AppCommand::SelectPlatformTarget(pt),
                    Message::SelectCropMode(cm) => AppCommand::SelectCropMode(cm),
                    Message::PanChanged(val) => AppCommand::SetPanOffset(val),
                    Message::ToggleAutoTrack => AppCommand::ToggleAutoTrack,
                    Message::SelectVisionSubjectMode(m) => {
                        AppCommand::SelectVisionSubjectMode(m)
                    }
                    Message::SelectVisionModelTier(t) => AppCommand::SelectVisionModelTier(t),
                    Message::ToggleBurnSubtitles => AppCommand::ToggleBurnSubtitles,
                    Message::SelectSubtitlePreset(sp) => AppCommand::SelectSubtitlePreset(sp),
                    Message::ToggleRemoveSilence => AppCommand::ToggleRemoveSilence,
                    Message::ToggleVoiceEnhance => AppCommand::ToggleVoiceEnhance,
                    Message::ToggleTikTokPostMode => AppCommand::ToggleTikTokPostMode,
                    Message::ToggleFacebookReel => AppCommand::ToggleFacebookReel,
                    Message::SetInCurrent => AppCommand::SetInPointToCurrent,
                    Message::SetOutCurrent => AppCommand::SetOutPointToCurrent,
                    Message::SelectPreset(p) => AppCommand::SelectPreset(p),
                    Message::JumpChapter(sec) => AppCommand::JumpToChapter(sec),
                    Message::YoutubeTitleChanged(s) | Message::SelectTitleVariant(s) => {
                        AppCommand::UpdateYoutubeTitle(s)
                    }
                    Message::PlatformCaptionChanged { target, value } => {
                        AppCommand::UpdatePlatformCaption { target, value }
                    }
                    Message::TogglePlayback => AppCommand::TogglePlayback,
                    Message::SeekBy(delta) => AppCommand::StepPlaybackBy(delta),
                    Message::ScrubPermille(p) => AppCommand::ScrubTimelinePermille(p),
                    Message::PickVideo => AppCommand::RequestPickVideo,
                    Message::PickFolder => AppCommand::RequestPickFolder,
                    Message::SwitchSavedProject(proj) => AppCommand::RequestSwitchSavedProject(proj),
                    Message::LoadDemo => AppCommand::RequestLoadDemo,
                    Message::RenderVerticalClip => AppCommand::RequestRenderVerticalClip,
                    Message::UpdateSettingsTimezone(tz) => AppCommand::UpdateSettingsTimezone(tz),
                    Message::UpdateSettingsBrandTags(tags) => {
                        AppCommand::UpdateSettingsBrandTags(tags)
                    }
                    Message::SelectSettingsTrendRegion(r) => {
                        AppCommand::SelectSettingsTrendRegion(r)
                    }
                    Message::SelectSettingsVisionMode(m) => {
                        AppCommand::SelectSettingsVisionMode(m)
                    }
                    Message::SelectSettingsVisionTier(t) => {
                        AppCommand::SelectSettingsVisionTier(t)
                    }
                    Message::ToggleSettingsAutoWhisper => AppCommand::ToggleSettingsAutoWhisper,
                    Message::ToggleSettingsTikTokMode => AppCommand::ToggleSettingsTikTokMode,
                    Message::SaveSettings => AppCommand::RequestSaveSettings,
                    Message::ConfigSaved(res) => AppCommand::ConfigSaved(res),
                    Message::ProjectImported {
                        project,
                        seo,
                        banner,
                    } => {
                        self.cached_video_handle = None;
                        AppCommand::ProjectImported {
                            project,
                            seo,
                            banner,
                        }
                    }
                    Message::ImportFailed(err) => AppCommand::ProjectImportFailed(err),
                    Message::ClipRendered(clip) => AppCommand::ClipRendered(clip),
                    Message::RenderFailed(err) => AppCommand::ClipRenderFailed(err),
                    Message::TelemetryLoaded(snap) => AppCommand::TelemetryReloaded(snap),
                    Message::PollVideoFrame | Message::PickedPath(_) => return Task::none(),
                };

                let effects = reduce(&mut self.model, cmd, self.use_cases.seo());
                self.interpret_effects(effects)
            }
        }
    }

    fn update_cached_handle(&mut self, frame: &FrameBuffer) {
        let should_replace = self
            .cached_video_handle
            .as_ref()
            .map(|(seq, _)| frame.seq.is_newer_than(*seq))
            .unwrap_or(true);
        if should_replace {
            let handle = image::Handle::from_rgba(
                frame.dims.width(),
                frame.dims.height(),
                frame.pixels.to_vec(),
            );
            self.cached_video_handle = Some((frame.seq, handle));
        }
    }

    fn interpret_effects(&mut self, effects: Vec<AppEffect>) -> Task<Message> {
        let mut tasks = Vec::new();
        for effect in effects {
            match effect {
                AppEffect::DecodeSingleFrame {
                    ffmpeg_bin,
                    path,
                    pos,
                    dims,
                } => {
                    self.awaiting_seek_frame = true;
                    self.use_cases
                        .decode_single_frame(&ffmpeg_bin, path, pos, dims);
                }
                AppEffect::StartPlaybackStream {
                    ffmpeg_bin,
                    path,
                    start,
                    dims,
                    fps,
                } => {
                    self.awaiting_seek_frame = true;
                    self.use_cases
                        .start_playback(&ffmpeg_bin, path, start, dims, fps);
                }
                AppEffect::StopPlaybackStream => {
                    self.awaiting_seek_frame = false;
                    self.use_cases.stop_playback();
                }
                AppEffect::ClearCachedFrames => {
                    self.cached_video_handle = None;
                    self.use_cases.clear_cached_frames();
                }
                AppEffect::OpenVideoFileDialog => {
                    let cases = self.use_cases.clone();
                    tasks.push(Task::future(async move {
                        let picked = tokio::task::spawn_blocking(move || cases.pick_video_file())
                            .await
                            .ok()
                            .flatten();
                        Message::PickedPath(picked)
                    }));
                }
                AppEffect::OpenFolderDialog => {
                    let cases = self.use_cases.clone();
                    tasks.push(Task::future(async move {
                        let picked =
                            tokio::task::spawn_blocking(move || cases.pick_project_folder())
                                .await
                                .ok()
                                .flatten();
                        Message::PickedPath(picked)
                    }));
                }
                AppEffect::ImportProject { path, cfg } => {
                    let cases = self.use_cases.clone();
                    tasks.push(Task::future(async move {
                        let res = tokio::task::spawn_blocking(move || {
                            cases.import_project(&path, &cfg)
                        })
                        .await;
                        match res {
                            Ok(Ok((project, seo))) => {
                                let banner = format!("Loaded project: {}", project.name);
                                Message::ProjectImported {
                                    project: Box::new(project),
                                    seo: Box::new(seo),
                                    banner,
                                }
                            }
                            Ok(Err(err)) => Message::ImportFailed(err),
                            Err(join_err) => Message::ImportFailed(
                                AppBoundaryError::ImportFailed(join_err.to_string()),
                            ),
                        }
                    }));
                }
                AppEffect::PrepareSavedProject { project, cfg } => {
                    let cases = self.use_cases.clone();
                    tasks.push(Task::future(async move {
                        let res = tokio::task::spawn_blocking(move || {
                            cases.prepare_saved_project(*project, &cfg)
                        })
                        .await;
                        match res {
                            Ok((proj, seo)) => {
                                let banner = format!("Loaded saved project: {}", proj.name);
                                Message::ProjectImported {
                                    project: Box::new(proj),
                                    seo: Box::new(seo),
                                    banner,
                                }
                            }
                            Err(join_err) => Message::ImportFailed(
                                AppBoundaryError::ImportFailed(join_err.to_string()),
                            ),
                        }
                    }));
                }
                AppEffect::LoadDemoVideo { cfg } => {
                    let cases = self.use_cases.clone();
                    tasks.push(Task::future(async move {
                        let res = tokio::task::spawn_blocking(move || {
                            cases.load_demo_project(&cfg)
                        })
                        .await;
                        match res {
                            Ok(Ok((project, seo))) => Message::ProjectImported {
                                project: Box::new(project),
                                seo: Box::new(seo),
                                banner: "Demo Video 16:9 ready. Click Play for 24fps GPU preview!"
                                    .to_string(),
                            },
                            Ok(Err(err)) => Message::ImportFailed(err),
                            Err(join_err) => Message::ImportFailed(
                                AppBoundaryError::MediaPipeline(join_err.to_string()),
                            ),
                        }
                    }));
                }
                AppEffect::RenderVerticalClip { cfg, job } => {
                    let cases = self.use_cases.clone();
                    tasks.push(Task::future(async move {
                        let res = tokio::task::spawn_blocking(move || {
                            cases.render_vertical_clip(&cfg, *job)
                        })
                        .await;
                        match res {
                            Ok(Ok(clip)) => Message::ClipRendered(Box::new(clip)),
                            Ok(Err(err)) => Message::RenderFailed(err),
                            Err(join_err) => Message::RenderFailed(
                                AppBoundaryError::RenderFailed(join_err.to_string()),
                            ),
                        }
                    }));
                }
                AppEffect::SaveConfig(cfg) => {
                    let cases = self.use_cases.clone();
                    tasks.push(Task::future(async move {
                        let res = tokio::task::spawn_blocking(move || cases.save_config(*cfg)).await;
                        match res {
                            Ok(Ok(saved)) => Message::ConfigSaved(Ok(Box::new(saved))),
                            Ok(Err(err)) => Message::ConfigSaved(Err(err)),
                            Err(join_err) => Message::ConfigSaved(Err(
                                AppBoundaryError::ConfigSaveFailed(join_err.to_string()),
                            )),
                        }
                    }));
                }
                AppEffect::RefreshTelemetry => {
                    let cases = self.use_cases.clone();
                    let fallback = self.model.telemetry.clone();
                    tasks.push(Task::future(async move {
                        let snap = tokio::task::spawn_blocking(move || cases.refresh_telemetry())
                            .await
                            .unwrap_or(fallback);
                        Message::TelemetryLoaded(Box::new(snap))
                    }));
                }
            }
        }
        Task::batch(tasks)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if self.model.studio.playback_status.is_playing() {
            iced::time::every(Duration::from_millis(16)).map(|_| Message::PollVideoFrame)
        } else if self.awaiting_seek_frame {
            iced::time::every(Duration::from_millis(80)).map(|_| Message::PollVideoFrame)
        } else {
            Subscription::none()
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let cached = self
            .cached_video_handle
            .as_ref()
            .map(|(_, handle)| handle);

        let body: Element<'_, Message> = match self.model.active_tab {
            NavTab::Dashboard => dashboard::view(&self.model),
            NavTab::Trends => secondary::view_trends(&self.model),
            NavTab::Studio => studio::view(&self.model, cached),
            NavTab::Calendar => secondary::view_calendar(&self.model),
            NavTab::Settings => settings::view(&self.model),
            NavTab::About => secondary::view_about(&self.model),
        };

        let content_area = scrollable(
            container(column![body].width(Fill)).padding(20).width(Fill),
        )
        .width(Fill)
        .height(Fill);

        container(row![sidebar::view(&self.model), content_area].height(Fill))
            .width(Fill)
            .height(Fill)
            .style(canvas_style(self.model.theme_mode))
            .into()
    }
}
