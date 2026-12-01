#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::application::{
    AppCommand, AppEffect, AppUseCases, ClipRendererPort, FileDialogPort, FrameDecoderPort,
    ProjectImporterPort, RuntimePorts, SeoAnalysisPort, TelemetryRepositoryPort, reduce,
};
use crate::domain::{
    ClipBuilderMode, DomainError, FrameBuffer, FrameSequence, OperationFeedback, PlaybackPosition,
    PlaybackStatus, RenderJob, StudioToolTab, ThemeMode, Validated, VideoDimensions,
};
use chrono::Utc;
use kanalcast_core::analytics::build_algorithm_report;
use kanalcast_core::config::AppConfig;
use kanalcast_core::models::{
    AlgorithmReport, ChapterMarker, ClipPreset, ClipResult, PlatformCredentialStatus,
    ProjectImport, ScheduledJob, SeoPackage, TitleScore, VerticalCropMode,
};
use kanalcast_core::seo::{generate_seo_package, score_title};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct FakeTelemetryRepository {
    pub initial_project: Option<ProjectImport>,
    pub ffmpeg_ok: bool,
}

impl TelemetryRepositoryPort for FakeTelemetryRepository {
    fn load_config(&self) -> AppConfig {
        AppConfig::default()
    }

    fn check_ffmpeg(&self, _cfg: &AppConfig) -> Option<String> {
        if self.ffmpeg_ok {
            Some("ffmpeg version test-mock".to_string())
        } else {
            None
        }
    }

    fn load_credentials(&self, _cfg: &AppConfig) -> Vec<PlatformCredentialStatus> {
        vec![PlatformCredentialStatus {
            platform: "YouTube".to_string(),
            configured: true,
            has_token: true,
            mode: "production".to_string(),
            details: "Ready".to_string(),
            expires_at: None,
            token_lifecycle: Some("production".to_string()),
        }]
    }

    fn load_algorithm_report(&self, cfg: &AppConfig) -> AlgorithmReport {
        build_algorithm_report(&[], &cfg.timezone)
    }

    fn load_jobs(&self) -> Vec<ScheduledJob> {
        Vec::new()
    }

    fn load_latest_project(&self) -> Option<ProjectImport> {
        self.initial_project.clone()
    }
}

#[derive(Default)]
pub struct FakeProjectImporter {
    pub fail_with: Option<String>,
}

impl ProjectImporterPort for FakeProjectImporter {
    fn import_project(&self, path: &Path, _cfg: &AppConfig) -> Result<ProjectImport, DomainError> {
        if let Some(ref msg) = self.fail_with {
            return Err(DomainError::ImportFailed(msg.clone()));
        }
        Ok(sample_project(&path.to_string_lossy()))
    }

    fn generate_demo_video(&self, _ffmpeg_bin: &str) -> Result<PathBuf, DomainError> {
        if let Some(ref msg) = self.fail_with {
            return Err(DomainError::MediaPipeline(msg.clone()));
        }
        Ok(PathBuf::from("fake_demo_16x9.mp4"))
    }
}

#[derive(Default)]
pub struct FakeClipRenderer {
    pub rendered_presets: Mutex<Vec<ClipPreset>>,
    pub fail_with: Option<String>,
}

impl ClipRendererPort for FakeClipRenderer {
    fn render_vertical_clip(
        &self,
        _cfg: &AppConfig,
        job: RenderJob<Validated>,
        output_path: &Path,
    ) -> Result<ClipResult, DomainError> {
        if let Some(ref msg) = self.fail_with {
            return Err(DomainError::RenderFailed(msg.clone()));
        }
        let (_input, preset) = job.into_preset_and_path();
        let duration_sec = (preset.end_sec - preset.start_sec).max(1.0);
        self.rendered_presets.lock().unwrap().push(preset);
        Ok(ClipResult {
            output_path: output_path.to_string_lossy().to_string(),
            thumbnail_path: None,
            duration_sec,
            width: 1080,
            height: 1920,
            size_bytes: 512_000,
            face_tracked: true,
            karaoke_burned: false,
            encoder_used: "fake-libx264".to_string(),
            silence_removed_sec: 0.0,
            voice_enhanced: false,
            bgm_mixed: false,
            word_level_synced: false,
        })
    }
}

#[derive(Default)]
pub struct FakeSeoAnalyzer;

impl SeoAnalysisPort for FakeSeoAnalyzer {
    fn generate_seo_package(&self, project: &ProjectImport, cfg: &AppConfig) -> SeoPackage {
        generate_seo_package(project, cfg)
    }

    fn score_title(&self, title: &str) -> TitleScore {
        score_title(title)
    }
}

#[derive(Default)]
pub struct FakeFrameDecoder {
    pub decode_calls: Mutex<Vec<(PathBuf, f64)>>,
    pub play_calls: Mutex<Vec<f64>>,
    pub stop_count: Mutex<usize>,
    pub next_frame: Mutex<Option<FrameBuffer>>,
}

impl FrameDecoderPort for FakeFrameDecoder {
    fn decode_single_frame(
        &self,
        _ffmpeg_bin: &str,
        path: PathBuf,
        target: PlaybackPosition,
        _dims: VideoDimensions,
    ) {
        self.decode_calls
            .lock()
            .unwrap()
            .push((path, target.seconds()));
    }

    fn start_playback(
        &self,
        _ffmpeg_bin: &str,
        _path: PathBuf,
        start: PlaybackPosition,
        _dims: VideoDimensions,
        _fps: u32,
    ) {
        self.play_calls.lock().unwrap().push(start.seconds());
    }

    fn stop(&self) {
        let mut count = self.stop_count.lock().unwrap();
        *count += 1;
    }

    fn clear_latest(&self) {
        *self.next_frame.lock().unwrap() = None;
    }

    fn take_latest_frame(&self, after_seq: FrameSequence) -> Option<FrameBuffer> {
        let mut slot = self.next_frame.lock().unwrap();
        let newer = slot.as_ref().is_some_and(|f| f.seq.is_newer_than(after_seq));
        if newer {
            slot.take()
        } else {
            None
        }
    }
}

#[derive(Default)]
pub struct FakeFileDialog {
    pub picked_video: Option<PathBuf>,
    pub picked_folder: Option<PathBuf>,
}

impl FileDialogPort for FakeFileDialog {
    fn pick_video_file(&self) -> Option<PathBuf> {
        self.picked_video.clone()
    }

    fn pick_project_folder(&self) -> Option<PathBuf> {
        self.picked_folder.clone()
    }
}

#[derive(Default)]
pub struct TestPorts {
    pub telemetry: FakeTelemetryRepository,
    pub importer: FakeProjectImporter,
    pub renderer: FakeClipRenderer,
    pub seo: FakeSeoAnalyzer,
    pub decoder: FakeFrameDecoder,
    pub dialog: FakeFileDialog,
}

impl RuntimePorts for TestPorts {
    type Telemetry = FakeTelemetryRepository;
    type Importer = FakeProjectImporter;
    type Renderer = FakeClipRenderer;
    type Seo = FakeSeoAnalyzer;
    type Decoder = FakeFrameDecoder;
    type Dialog = FakeFileDialog;

    fn telemetry(&self) -> &Self::Telemetry {
        &self.telemetry
    }

    fn importer(&self) -> &Self::Importer {
        &self.importer
    }

    fn renderer(&self) -> &Self::Renderer {
        &self.renderer
    }

    fn seo(&self) -> &Self::Seo {
        &self.seo
    }

    fn decoder(&self) -> &Self::Decoder {
        &self.decoder
    }

    fn dialog(&self) -> &Self::Dialog {
        &self.dialog
    }
}

pub fn sample_project(video_path: &str) -> ProjectImport {
    ProjectImport {
        id: "proj-fake-1".to_string(),
        name: "Tidur 24 Jam".to_string(),
        root_dir: "D:\\sample".to_string(),
        master_video_path: Some(video_path.to_string()),
        share_video_path: None,
        narration_text: "Apa yang terjadi pada otak jika tidak tidur 24 jam penuh.".to_string(),
        chapters: vec![ChapterMarker {
            index: 1,
            start_sec: 0.0,
            end_sec: 15.0,
            title: "Intro & Hook".to_string(),
            narration_excerpt: None,
        }],
        recommended_clips: vec![
            ClipPreset {
                id: "clip-1".to_string(),
                label: "Hook Otak".to_string(),
                start_sec: 2.0,
                end_sec: 18.0,
                crop_mode: VerticalCropMode::Crop,
                ..ClipPreset::default()
            },
            ClipPreset {
                id: "clip-2".to_string(),
                label: "Micro Sleep".to_string(),
                start_sec: 20.0,
                end_sec: 35.0,
                crop_mode: VerticalCropMode::PadBlur,
                ..ClipPreset::default()
            },
        ],
        probe: Some(kanalcast_core::models::VideoProbe {
            path: video_path.to_string(),
            width: 1920,
            height: 1080,
            duration_sec: 45.0,
            fps: 30.0,
            video_codec: "h264".to_string(),
            audio_codec: Some("aac".to_string()),
            size_bytes: 2_048_000,
            bitrate_kbps: 2400,
        }),
        created_at: Utc::now(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_loads_fake_telemetry_and_schedules_initial_decode() {
        let mut ports = TestPorts::default();
        ports.telemetry.ffmpeg_ok = true;
        ports.telemetry.initial_project = Some(sample_project("D:\\demo\\master.mp4"));

        let cases = AppUseCases::new(Arc::new(ports));
        let (model, initial_decode) = cases.bootstrap();

        assert!(model.telemetry.ffmpeg_version.is_some());
        assert!(model.studio.project.is_some());
        assert!(model.studio.title_score.is_some());
        assert!(initial_decode.is_some());
    }

    #[test]
    fn mvu_reducer_orchestrates_import_play_render_and_error_paths_with_fakes() {
        let ports = Arc::new(TestPorts::default());
        let cases = AppUseCases::new(Arc::clone(&ports));
        let (mut model, _) = cases.bootstrap();

        // Render without active project yields typed DomainError::NoActiveProject feedback.
        let no_proj_fx = reduce(&mut model, AppCommand::RequestRenderVerticalClip, cases.seo());
        assert!(no_proj_fx.is_empty());
        assert!(matches!(model.studio.feedback, OperationFeedback::Error(_)));

        // Import demo project via fake importer -> updates studio + emits ClearCachedFrames & DecodeSingleFrame.
        let cfg = model.telemetry.config.clone();
        let (proj, pkg) = cases.load_demo_project(&cfg).expect("fake demo import");
        let fx = reduce(
            &mut model,
            AppCommand::ProjectImported {
                project: Box::new(proj),
                seo: Box::new(pkg),
                banner: "Loaded".to_string(),
            },
            cases.seo(),
        );
        assert!(fx.iter().any(|e| matches!(e, AppEffect::DecodeSingleFrame { .. })));
        assert_eq!(model.studio.montage_segments.len(), 2);

        // Toggle theme & tool tab cleanly.
        let _ = reduce(&mut model, AppCommand::ToggleTheme, cases.seo());
        assert_eq!(model.theme_mode, ThemeMode::Light);
        let _ = reduce(
            &mut model,
            AppCommand::SelectToolTab(StudioToolTab::Framing),
            cases.seo(),
        );
        assert_eq!(model.studio.tool_tab, StudioToolTab::Framing);

        // Toggle playback starts stream; toggling again stops stream.
        let play_fx = reduce(&mut model, AppCommand::TogglePlayback, cases.seo());
        assert_eq!(model.studio.playback_status, PlaybackStatus::Playing);
        assert!(matches!(
            play_fx.as_slice(),
            [AppEffect::StartPlaybackStream { .. }]
        ));

        let stop_fx = reduce(&mut model, AppCommand::TogglePlayback, cases.seo());
        assert_eq!(model.studio.playback_status, PlaybackStatus::Paused);
        assert!(matches!(stop_fx.as_slice(), [AppEffect::StopPlaybackStream]));

        // Render active montage via FakeClipRenderer + typestate Validated job.
        let _ = reduce(
            &mut model,
            AppCommand::SelectBuilderMode(ClipBuilderMode::Montage),
            cases.seo(),
        );
        let render_fx = reduce(&mut model, AppCommand::RequestRenderVerticalClip, cases.seo());
        match render_fx.into_iter().next().expect("render effect") {
            AppEffect::RenderVerticalClip { cfg, job } => {
                let clip = cases.render_vertical_clip(&cfg, job).expect("fake render");
                let _ = reduce(&mut model, AppCommand::ClipRendered(Box::new(clip)), cases.seo());
            }
            _ => panic!("expected RenderVerticalClip effect"),
        }
        assert_eq!(model.studio.rendered_clips.len(), 1);
        assert!(matches!(model.studio.feedback, OperationFeedback::Success(_)));
        assert_eq!(ports.renderer.rendered_presets.lock().unwrap().len(), 1);
    }

    #[test]
    fn importer_failure_propagates_cleanly_without_losing_previous_state() {
        let mut ports = TestPorts::default();
        ports.importer.fail_with = Some("Disk corrupted".to_string());
        let cases = AppUseCases::new(Arc::new(ports));
        let (mut model, _) = cases.bootstrap();

        let err = cases
            .import_project(Path::new("broken.mp4"), &model.telemetry.config)
            .expect_err("should fail cleanly");
        let _ = reduce(&mut model, AppCommand::ProjectImportFailed(err), cases.seo());
        assert!(matches!(
            model.studio.feedback,
            OperationFeedback::Error(ref s) if s.contains("Disk corrupted")
        ));
    }

    #[test]
    fn pan_offset_and_auto_track_update_framing_mode() {
        let ports = Arc::new(TestPorts::default());
        let cases = AppUseCases::new(ports);
        let (mut model, _) = cases.bootstrap();

        let _ = reduce(
            &mut model,
            AppCommand::SelectCropMode(VerticalCropMode::PadBlur),
            cases.seo(),
        );
        assert_eq!(model.studio.crop_mode, VerticalCropMode::PadBlur);

        let _ = reduce(&mut model, AppCommand::SetPanOffset(-4.0), cases.seo());
        assert_eq!(model.studio.pan_offset.value(), -1.0);

        // Toggle auto-track off then back on -> switches crop mode back to Crop 9:16.
        let _ = reduce(&mut model, AppCommand::ToggleAutoTrack, cases.seo());
        assert!(!model.studio.auto_track_face);
        let _ = reduce(&mut model, AppCommand::ToggleAutoTrack, cases.seo());
        assert!(model.studio.auto_track_face);
        assert_eq!(model.studio.crop_mode, VerticalCropMode::Crop);
    }

    #[test]
    fn set_in_out_and_scrub_clamp_to_video_duration() {
        let mut ports = TestPorts::default();
        ports.telemetry.initial_project = Some(sample_project("D:\\demo\\vid.mp4"));
        let cases = AppUseCases::new(Arc::new(ports));
        let (mut model, _) = cases.bootstrap();

        let fx = reduce(
            &mut model,
            AppCommand::ScrubTimelinePermille(500.0),
            cases.seo(),
        );
        assert!(matches!(fx.as_slice(), [AppEffect::DecodeSingleFrame { .. }]));
        assert!((model.studio.playback_pos.seconds() - 22.5).abs() < 1e-6);

        let _ = reduce(&mut model, AppCommand::SetInPointToCurrent, cases.seo());
        assert!((model.studio.clip_range.start_sec() - 22.5).abs() < 1e-6);

        let _ = reduce(&mut model, AppCommand::StepPlaybackBy(10.0), cases.seo());
        let _ = reduce(&mut model, AppCommand::SetOutPointToCurrent, cases.seo());
        assert!((model.studio.clip_range.end_sec() - 32.5).abs() < 1e-6);
    }

    #[test]
    fn preset_selection_and_chapter_jump_schedule_decode() {
        let mut ports = TestPorts::default();
        let proj = sample_project("D:\\demo\\vid.mp4");
        let second_preset = proj.recommended_clips[1].clone();
        ports.telemetry.initial_project = Some(proj);
        let cases = AppUseCases::new(Arc::new(ports));
        let (mut model, _) = cases.bootstrap();

        let fx1 = reduce(
            &mut model,
            AppCommand::SelectPreset(Box::new(second_preset)),
            cases.seo(),
        );
        assert!(matches!(fx1.as_slice(), [AppEffect::DecodeSingleFrame { .. }]));
        assert_eq!(model.studio.selected_preset_id.as_deref(), Some("clip-2"));
        assert_eq!(model.studio.crop_mode, VerticalCropMode::PadBlur);

        let fx2 = reduce(&mut model, AppCommand::JumpToChapter(12.0), cases.seo());
        assert!(matches!(fx2.as_slice(), [AppEffect::DecodeSingleFrame { .. }]));
        assert!((model.studio.playback_pos.seconds() - 12.0).abs() < 1e-6);
    }

    #[test]
    fn stale_sequence_frames_are_ignored() {
        let ports = Arc::new(TestPorts::default());
        let cases = AppUseCases::new(ports);
        let (mut model, _) = cases.bootstrap();
        let dims = VideoDimensions::from_source_scaled(640, 360, 640, 360);

        let frame5 = FrameBuffer::try_new(
            dims,
            vec![5; dims.rgba_byte_len()],
            PlaybackPosition::clamped(5.0, 30.0),
            FrameSequence::new(5),
        )
        .expect("f5");
        let _ = reduce(&mut model, AppCommand::FrameDecoded(frame5), cases.seo());
        assert_eq!(
            model.current_frame.as_ref().map(|f| f.seq),
            Some(FrameSequence::new(5))
        );

        let stale2 = FrameBuffer::try_new(
            dims,
            vec![2; dims.rgba_byte_len()],
            PlaybackPosition::clamped(2.0, 30.0),
            FrameSequence::new(2),
        )
        .expect("f2");
        let _ = reduce(&mut model, AppCommand::FrameDecoded(stale2), cases.seo());
        assert_eq!(
            model.current_frame.as_ref().map(|f| f.seq),
            Some(FrameSequence::new(5))
        );
    }

    #[test]
    fn youtube_title_updates_and_clears_ctr_score() {
        let ports = Arc::new(TestPorts::default());
        let cases = AppUseCases::new(ports);
        let (mut model, _) = cases.bootstrap();

        let _ = reduce(
            &mut model,
            AppCommand::UpdateYoutubeTitle(
                "Apa yang Terjadi pada Otak Jika Tidak Tidur 24 Jam?".to_string(),
            ),
            cases.seo(),
        );
        assert!(model.studio.title_score.as_ref().is_some_and(|s| s.score >= 85));

        let _ = reduce(
            &mut model,
            AppCommand::UpdateYoutubeTitle("   ".to_string()),
            cases.seo(),
        );
        assert!(model.studio.title_score.is_none());
    }
}
