use crate::error::{KanalCastError, Result};
use crate::models::{ClipPreset, PlatformPayload};
use crate::scheduler::ScheduleRequest;
use std::path::PathBuf;

fn validate_clip_range(start_sec: f64, end_sec: f64) -> Result<(f64, f64)> {
    if !start_sec.is_finite() || !end_sec.is_finite() || start_sec < 0.0 || end_sec <= start_sec {
        return Err(KanalCastError::Validation(format!(
            "Invalid clip range: start ({start_sec:.2}s) must be >= 0 and < end ({end_sec:.2}s)."
        )));
    }
    Ok((start_sec, end_sec))
}

fn validate_pan_offset(pan: f32) -> Result<f32> {
    if !pan.is_finite() || !(-1.0..=1.0).contains(&pan) {
        return Err(KanalCastError::Validation(format!(
            "Invalid horizontal pan offset ({pan}); expected a finite value in [-1.0, 1.0]."
        )));
    }
    Ok(pan)
}

/// Validates a clip or Highlight Montage render preset before spawning FFmpeg.
pub fn validate_render_preset(
    source_path: PathBuf,
    mut preset: ClipPreset,
) -> Result<(PathBuf, ClipPreset)> {
    if source_path.as_os_str().is_empty() {
        return Err(KanalCastError::Validation(
            "Source video path cannot be empty.".into(),
        ));
    }
    let (start_sec, end_sec) = validate_clip_range(preset.start_sec, preset.end_sec)?;
    let pan = validate_pan_offset(preset.crop_x_offset)?;
    preset.start_sec = start_sec;
    preset.end_sec = end_sec;
    preset.crop_x_offset = pan;

    if let Some(ref segs) = preset.montage_segments {
        if !segs.is_empty() {
            if segs.len() < 2 {
                return Err(KanalCastError::Validation(format!(
                    "Highlight Montage requires at least 2 scenes (got {}).",
                    segs.len()
                )));
            }
            for seg in segs {
                validate_clip_range(seg.start_sec, seg.end_sec)?;
            }
        }
    }

    Ok((source_path, preset))
}

/// Validates a publishing/scheduling request's caption and media invariants.
pub fn validate_schedule_request(req: ScheduleRequest) -> Result<ScheduleRequest> {
    let has_caption = match &req.payload {
        PlatformPayload::Youtube(yt) => !yt.title.trim().is_empty(),
        PlatformPayload::Instagram(_) | PlatformPayload::Tiktok(_) => true,
        PlatformPayload::Facebook(fb) => {
            !fb.title.trim().is_empty() || !fb.description.trim().is_empty()
        }
        PlatformPayload::Threads(th) => !th.text.trim().is_empty() || th.attach_video,
    };
    if !has_caption {
        return Err(KanalCastError::Validation(
            "Title or caption cannot be empty for this platform.".into(),
        ));
    }

    let needs_video = !matches!(
        &req.payload,
        PlatformPayload::Threads(th) if !th.attach_video
    );
    if needs_video && req.local_video_path.trim().is_empty() {
        return Err(KanalCastError::Validation(
            "Local video file path cannot be empty.".into(),
        ));
    }

    Ok(req)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{MontageSegment, ThreadsOptions, VerticalCropMode, YoutubeOptions};
    use chrono::Utc;

    #[test]
    fn render_preset_validation_rejects_bad_ranges_pan_and_short_montage() {
        let bad_range = ClipPreset {
            start_sec: 20.0,
            end_sec: 5.0,
            ..ClipPreset::default()
        };
        assert!(validate_render_preset(PathBuf::from("a.mp4"), bad_range).is_err());

        let bad_pan = ClipPreset {
            start_sec: 0.0,
            end_sec: 15.0,
            crop_x_offset: 1.5,
            ..ClipPreset::default()
        };
        assert!(validate_render_preset(PathBuf::from("a.mp4"), bad_pan).is_err());

        let short_montage = ClipPreset {
            start_sec: 0.0,
            end_sec: 15.0,
            montage_segments: Some(vec![MontageSegment {
                start_sec: 0.0,
                end_sec: 4.0,
                role: "Hook".into(),
                note: String::new(),
            }]),
            ..ClipPreset::default()
        };
        assert!(validate_render_preset(PathBuf::from("a.mp4"), short_montage).is_err());

        let ok = ClipPreset {
            start_sec: 2.0,
            end_sec: 20.0,
            crop_x_offset: -0.25,
            crop_mode: VerticalCropMode::SplitTopFace,
            ..ClipPreset::default()
        };
        let (path, validated) =
            validate_render_preset(PathBuf::from("clip.mp4"), ok).expect("valid preset");
        assert_eq!(path, PathBuf::from("clip.mp4"));
        assert_eq!(validated.crop_mode, VerticalCropMode::SplitTopFace);
    }

    #[test]
    fn schedule_request_validation_enforces_caption_and_media() {
        let empty_yt = ScheduleRequest {
            project_id: None,
            local_video_path: "video.mp4".into(),
            scheduled_for: Utc::now(),
            force_queue: false,
            payload: PlatformPayload::Youtube(YoutubeOptions {
                title: "   ".into(),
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
        assert!(validate_schedule_request(empty_yt).is_err());

        let text_threads = ScheduleRequest {
            project_id: None,
            local_video_path: String::new(),
            scheduled_for: Utc::now(),
            force_queue: false,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: "Update workflow baru".into(),
                attach_video: false,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: Vec::new(),
                is_made_with_ai: false,
            }),
        };
        assert!(validate_schedule_request(text_threads).is_ok());

        let video_threads_empty = ScheduleRequest {
            project_id: None,
            local_video_path: "  ".into(),
            scheduled_for: Utc::now(),
            force_queue: false,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: "With video".into(),
                attach_video: true,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: Vec::new(),
                is_made_with_ai: false,
            }),
        };
        assert!(validate_schedule_request(video_threads_empty).is_err());
    }
}
