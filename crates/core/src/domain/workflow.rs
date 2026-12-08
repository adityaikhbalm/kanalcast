use super::error::DomainError;
use super::value_objects::{ClipRange, PanOffset};
use crate::models::{ClipPreset, MontageSegment, PlatformPayload, VerticalCropMode};
use crate::scheduler::ScheduleRequest;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

/// Typestate marker: request constructed from UI/IPC before domain invariant verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draft;

/// Typestate marker: request statically proven valid for downstream execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Validated;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipBuilderMode {
    #[default]
    Standalone,
    Montage,
}

/// Compile-time Typestate separating unvalidated render drafts from validated FFmpeg jobs.
#[derive(Debug, Clone)]
pub struct RenderRequest<State> {
    source_path: PathBuf,
    preset: ClipPreset,
    range: ClipRange,
    pan: PanOffset,
    builder_mode: ClipBuilderMode,
    _state: PhantomData<State>,
}

impl RenderRequest<Draft> {
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        source_path: PathBuf,
        preset_id: String,
        range: ClipRange,
        crop_mode: VerticalCropMode,
        pan: PanOffset,
        auto_track_face: bool,
        builder_mode: ClipBuilderMode,
        montage_segments: Vec<MontageSegment>,
        montage_crossfade: bool,
    ) -> Self {
        let (montage_segs_opt, montage_trans_opt) = if builder_mode == ClipBuilderMode::Montage {
            (
                Some(montage_segments),
                Some(if montage_crossfade {
                    "crossfade".to_string()
                } else {
                    "cut".to_string()
                }),
            )
        } else {
            (None, None)
        };

        let preset = ClipPreset {
            id: preset_id,
            label: "9:16 Klip".to_string(),
            start_sec: range.start_sec(),
            end_sec: range.end_sec(),
            crop_mode,
            crop_x_offset: pan.value(),
            auto_track_face,
            burn_subtitles: false,
            montage_segments: montage_segs_opt,
            montage_transition: montage_trans_opt,
            ..ClipPreset::default()
        };

        Self {
            source_path,
            preset,
            range,
            pan,
            builder_mode,
            _state: PhantomData,
        }
    }

    pub fn from_clip_preset(source_path: PathBuf, preset: ClipPreset) -> Result<Self, DomainError> {
        let range = ClipRange::try_new(preset.start_sec, preset.end_sec)?;
        let pan = PanOffset::try_new(preset.crop_x_offset)?;
        let builder_mode = if preset
            .montage_segments
            .as_ref()
            .is_some_and(|segs| !segs.is_empty())
        {
            ClipBuilderMode::Montage
        } else {
            ClipBuilderMode::Standalone
        };
        Ok(Self {
            source_path,
            preset,
            range,
            pan,
            builder_mode,
            _state: PhantomData,
        })
    }

    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        let clean = label.into();
        if !clean.trim().is_empty() {
            self.preset.label = clean;
        }
        self
    }

    #[must_use]
    pub fn with_subtitle_and_dsp(
        mut self,
        burn_subtitles: bool,
        subtitle_style: impl Into<String>,
        remove_silence: bool,
        voice_enhance: bool,
    ) -> Self {
        self.preset.burn_subtitles = burn_subtitles;
        self.preset.subtitle_style = subtitle_style.into();
        self.preset.remove_silence = remove_silence;
        self.preset.voice_enhance = voice_enhance;
        self
    }

    #[must_use]
    pub fn with_vision(
        mut self,
        subject_mode: Option<String>,
        model_tier: Option<String>,
    ) -> Self {
        self.preset.vision_subject_mode = subject_mode;
        self.preset.vision_model_tier = model_tier;
        self
    }

    pub fn validate(mut self) -> Result<RenderRequest<Validated>, DomainError> {
        if self.source_path.as_os_str().is_empty() {
            return Err(DomainError::EmptyVideoPath);
        }
        let validated_range = ClipRange::try_new(self.range.start_sec(), self.range.end_sec())?;
        let validated_pan = PanOffset::try_new(self.pan.value())?;
        self.preset.start_sec = validated_range.start_sec();
        self.preset.end_sec = validated_range.end_sec();
        self.preset.crop_x_offset = validated_pan.value();

        if self.builder_mode == ClipBuilderMode::Montage {
            let seg_count = self
                .preset
                .montage_segments
                .as_ref()
                .map_or(0, Vec::len);
            if seg_count < 2 {
                return Err(DomainError::InsufficientMontageSegments {
                    required: 2,
                    actual: seg_count,
                });
            }
            if let Some(ref segs) = self.preset.montage_segments {
                for seg in segs {
                    ClipRange::try_new(seg.start_sec, seg.end_sec)?;
                }
            }
        }

        Ok(RenderRequest {
            source_path: self.source_path,
            preset: self.preset,
            range: validated_range,
            pan: validated_pan,
            builder_mode: self.builder_mode,
            _state: PhantomData,
        })
    }
}

impl RenderRequest<Validated> {
    #[must_use]
    pub fn into_preset_and_path(self) -> (PathBuf, ClipPreset) {
        (self.source_path, self.preset)
    }

    #[must_use]
    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    #[must_use]
    pub const fn preset(&self) -> &ClipPreset {
        &self.preset
    }

    #[must_use]
    pub const fn range(&self) -> ClipRange {
        self.range
    }
}

/// Compile-time Typestate separating unvalidated schedule drafts from validated queue requests.
#[derive(Debug, Clone)]
pub struct ScheduleJobRequest<State> {
    inner: ScheduleRequest,
    _state: PhantomData<State>,
}

impl ScheduleJobRequest<Draft> {
    #[must_use]
    pub fn new(inner: ScheduleRequest) -> Self {
        Self {
            inner,
            _state: PhantomData,
        }
    }

    pub fn validate(self) -> Result<ScheduleJobRequest<Validated>, DomainError> {
        let has_caption = match &self.inner.payload {
            PlatformPayload::Youtube(yt) => !yt.title.trim().is_empty(),
            PlatformPayload::Instagram(ig) => !ig.caption.trim().is_empty(),
            PlatformPayload::Tiktok(tt) => !tt.caption.trim().is_empty(),
            PlatformPayload::Facebook(fb) => {
                !fb.title.trim().is_empty() || !fb.description.trim().is_empty()
            }
            PlatformPayload::Threads(th) => !th.text.trim().is_empty(),
        };
        if !has_caption {
            return Err(DomainError::EmptyScheduleCaption);
        }

        let needs_video = !matches!(
            &self.inner.payload,
            PlatformPayload::Threads(th) if !th.attach_video
        );
        if needs_video && self.inner.local_video_path.trim().is_empty() {
            return Err(DomainError::EmptyVideoPath);
        }

        Ok(ScheduleJobRequest {
            inner: self.inner,
            _state: PhantomData,
        })
    }
}

impl ScheduleJobRequest<Validated> {
    #[must_use]
    pub fn into_inner(self) -> ScheduleRequest {
        self.inner
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::models::{ThreadsOptions, YoutubeOptions};
    use chrono::Utc;

    #[test]
    fn typestate_render_request_rejects_empty_path_or_short_montage() {
        let range = ClipRange::try_new(0.0, 15.0).expect("valid range");
        let empty = RenderRequest::new(
            PathBuf::new(),
            "id".into(),
            range,
            VerticalCropMode::Crop,
            PanOffset::CENTER,
            false,
            ClipBuilderMode::Standalone,
            Vec::new(),
            true,
        );
        assert_eq!(empty.validate().unwrap_err(), DomainError::EmptyVideoPath);

        let short_montage = RenderRequest::new(
            PathBuf::from("video.mp4"),
            "m".into(),
            range,
            VerticalCropMode::Crop,
            PanOffset::CENTER,
            true,
            ClipBuilderMode::Montage,
            vec![MontageSegment {
                start_sec: 0.0,
                end_sec: 4.0,
                role: "Hook".into(),
                note: String::new(),
            }],
            true,
        );
        assert_eq!(
            short_montage.validate().unwrap_err(),
            DomainError::InsufficientMontageSegments {
                required: 2,
                actual: 1
            }
        );
    }

    #[test]
    fn from_clip_preset_validates_and_produces_core_preset() {
        let mut bad = ClipPreset {
            start_sec: 20.0,
            end_sec: 5.0,
            ..ClipPreset::default()
        };
        assert!(RenderRequest::from_clip_preset(PathBuf::from("a.mp4"), bad.clone()).is_err());

        bad.start_sec = 4.0;
        bad.end_sec = 22.0;
        bad.crop_x_offset = 0.4;
        bad.crop_mode = VerticalCropMode::SplitTopFace;
        bad.auto_track_face = true;

        let req = RenderRequest::from_clip_preset(PathBuf::from("clip.mp4"), bad)
            .expect("valid draft")
            .with_subtitle_and_dsp(true, "karaoke", true, true)
            .validate()
            .expect("valid request");
        let (path, preset) = req.into_preset_and_path();
        assert_eq!(path, PathBuf::from("clip.mp4"));
        assert_eq!(preset.crop_mode, VerticalCropMode::SplitTopFace);
        assert!(preset.burn_subtitles);
        assert_eq!(preset.subtitle_style, "karaoke");
        assert!(preset.remove_silence);
        assert!(preset.voice_enhance);
    }

    #[test]
    fn schedule_job_request_enforces_caption_and_media_invariants() {
        let empty_yt = ScheduleRequest {
            project_id: None,
            local_video_path: "video.mp4".into(),
            scheduled_for: Utc::now(),
            force_queue: false,
            payload: PlatformPayload::Youtube(YoutubeOptions {
                title: "  ".into(),
                description: String::new(),
                tags: Vec::new(),
                category_id: "22".into(),
                default_language: "id".into(),
                privacy_status: "private".into(),
                made_for_kids: false,
                contains_synthetic_media: false,
                thumbnail_path: None,
                caption_srt_path: None,
                playlist_id: None,
                publish_at: None,
                is_short: true,
                related_video_id: None,
                first_comment: None,
            }),
        };
        assert_eq!(
            ScheduleJobRequest::new(empty_yt).validate().unwrap_err(),
            DomainError::EmptyScheduleCaption
        );

        let text_only_threads = ScheduleRequest {
            project_id: None,
            local_video_path: String::new(),
            scheduled_for: Utc::now(),
            force_queue: false,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: "Update workflow baru hari ini".into(),
                attach_video: false,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: Vec::new(),
                is_made_with_ai: false,
            }),
        };
        assert!(ScheduleJobRequest::new(text_only_threads).validate().is_ok());

        let video_threads_missing_path = ScheduleRequest {
            project_id: None,
            local_video_path: "   ".into(),
            scheduled_for: Utc::now(),
            force_queue: false,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: "Dengan video".into(),
                attach_video: true,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: Vec::new(),
                is_made_with_ai: false,
            }),
        };
        assert_eq!(
            ScheduleJobRequest::new(video_threads_missing_path)
                .validate()
                .unwrap_err(),
            DomainError::EmptyVideoPath
        );
    }
}
