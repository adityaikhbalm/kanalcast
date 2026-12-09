use crate::args::PublishArgs;
use crate::io_safety::{
    validate_cli_path, IMAGE_EXTENSIONS, SRT_EXTENSIONS, VIDEO_EXTENSIONS,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use kanalcast_core::config::AppConfig;
use kanalcast_core::models::{
    FacebookOptions, InstagramOptions, Platform, PlatformPayload, ThreadsOptions, TiktokOptions,
    VideoProbe, YoutubeOptions,
};
use kanalcast_core::platforms::threads::split_thread_posts;
use kanalcast_core::scheduler::ScheduleRequest;

/// Validates all file paths attached to a publish/preflight command.
pub fn validate_publish_paths(args: &PublishArgs) -> Result<()> {
    if let Some(ref video) = args.video {
        validate_cli_path(video, "video file", Some(VIDEO_EXTENSIONS), true)?;
    }
    if let Some(ref thumb) = args.thumbnail {
        validate_cli_path(thumb, "thumbnail file", Some(IMAGE_EXTENSIONS), true)?;
    }
    if let Some(ref srt) = args.srt {
        validate_cli_path(srt, "subtitle SRT", Some(SRT_EXTENSIONS), true)?;
    }
    Ok(())
}

/// Parses `--platform`, computes whether a video file is required, and builds a normalized
/// `ScheduleRequest` shared identically by `schedule` and `preflight`.
pub fn build_schedule_request(
    args: &PublishArgs,
    cfg: &AppConfig,
    probe: Option<&VideoProbe>,
) -> Result<(Platform, bool, ScheduleRequest)> {
    let plat: Platform = args
        .platform
        .parse()
        .map_err(|e: String| anyhow::anyhow!(e))?;
    let attach_threads_video =
        matches!(plat, Platform::Threads) && !args.text_only && args.video.is_some();
    let needs_video = !matches!(plat, Platform::Threads) || attach_threads_video;

    let scheduled_for = match args.at {
        Some(ref raw) => DateTime::parse_from_rfc3339(raw)?.with_timezone(&Utc),
        None => Utc::now(),
    };

    let tag_list: Vec<String> = args
        .tags
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let payload = match plat {
        Platform::Youtube => PlatformPayload::Youtube(YoutubeOptions {
            title: args.title.clone(),
            description: args.description.clone(),
            tags: tag_list,
            category_id: cfg.youtube_default_category_id.clone(),
            default_language: cfg.default_language.clone(),
            privacy_status: if cfg.youtube_audit_locked_private {
                "private".into()
            } else {
                "public".into()
            },
            made_for_kids: false,
            contains_synthetic_media: false,
            thumbnail_path: args
                .thumbnail
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            caption_srt_path: args.srt.as_ref().map(|p| p.to_string_lossy().into_owned()),
            playlist_id: args.playlist_id.clone(),
            publish_at: None,
            is_short: probe
                .map(|p| p.height >= p.width && p.duration_sec <= 180.0)
                .unwrap_or(false),
            related_video_id: None,
            first_comment: None,
        }),
        Platform::Instagram => PlatformPayload::Instagram(InstagramOptions {
            caption: if args.description.is_empty() {
                args.title.clone()
            } else {
                args.description.clone()
            },
            share_to_feed: true,
            cover_url: None,
            thumb_offset_ms: Some(1500),
            is_trial_reel: false,
            is_ai_generated: false,
            first_comment: None,
        }),
        Platform::Tiktok => PlatformPayload::Tiktok(TiktokOptions {
            caption: if args.description.is_empty() {
                args.title.clone()
            } else {
                args.description.clone()
            },
            post_mode: cfg.tiktok_post_mode.clone(),
            privacy_level: "PUBLIC_TO_EVERYONE".into(),
            disable_duet: false,
            disable_comment: false,
            disable_stitch: false,
            is_aigc: false,
            cover_timestamp_ms: Some(1500),
        }),
        Platform::Facebook => {
            let as_reel = probe
                .map(|p| p.is_vertical() && p.duration_sec <= 90.0)
                .unwrap_or(false);
            PlatformPayload::Facebook(FacebookOptions {
                title: args.title.clone(),
                description: args.description.clone(),
                as_reel,
                scheduled_publish_time: None,
                first_comment: None,
            })
        }
        Platform::Threads => {
            let raw = if args.description.is_empty() {
                args.title.as_str()
            } else {
                args.description.as_str()
            };
            let (root, extra_posts) = split_thread_posts(raw);
            PlatformPayload::Threads(ThreadsOptions {
                text: root,
                attach_video: attach_threads_video,
                topic_tag: args.topic_tag.clone(),
                reply_control: args.reply_control.as_str().to_string(),
                extra_posts,
                is_made_with_ai: false,
            })
        }
    };

    let local_video_path = if needs_video {
        args.video
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        String::new()
    };

    Ok((
        plat,
        needs_video,
        ScheduleRequest {
            project_id: None,
            local_video_path,
            scheduled_for,
            payload,
            force_queue: args.force_queue,
        },
    ))
}
