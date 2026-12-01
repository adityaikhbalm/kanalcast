use crate::models::{Platform, VideoProbe};

/// Validates a probed video against official platform delivery constraints.
/// Returns a list of human-readable warnings/errors; empty vec means fully compliant.
pub fn validate_for_platform(probe: &VideoProbe, platform: Platform) -> Vec<String> {
    validate_for_platform_with_short(probe, platform, false)
}

pub fn validate_for_platform_with_short(
    probe: &VideoProbe,
    platform: Platform,
    is_short: bool,
) -> Vec<String> {
    let mut issues = Vec::new();

    if probe.video_codec != "h264" && probe.video_codec != "hevc" {
        issues.push(format!(
            "Codec '{}' may be rejected or re-transcoded poorly; recommend H.264 (libx264).",
            probe.video_codec
        ));
    }

    match platform {
        Platform::Youtube => {
            if probe.size_bytes > 256 * 1024 * 1024 * 1024 {
                issues.push("Exceeds YouTube 256 GB max file size.".into());
            }
            if probe.duration_sec <= 0.0 {
                issues.push("Video duration is 0s.".into());
            }
            if is_short {
                if probe.width > probe.height {
                    issues.push(format!(
                        "YouTube Shorts requires vertical (9:16) or square (1:1) aspect ratio (got {}x{}). Render a 9:16 clip first.",
                        probe.width, probe.height
                    ));
                }
                if probe.duration_sec > 180.0 {
                    issues.push(format!(
                        "YouTube Shorts max duration is 3 minutes / 180s (got {:.1}s). Trim clip to <= 180s.",
                        probe.duration_sec
                    ));
                }
            }
        }
        Platform::Instagram => {
            if !probe.is_vertical() {
                issues.push(format!(
                    "Instagram Reels API strongly prefers 9:16 vertical video (got {}x{}). Use Auto-Clip 9:16.",
                    probe.width, probe.height
                ));
            }
            if probe.duration_sec < 3.0 || probe.duration_sec > 90.0 {
                issues.push(format!(
                    "Instagram Reels API target duration is 3-90s (got {:.1}s). Trim clip to <= 90s.",
                    probe.duration_sec
                ));
            }
            if probe.size_bytes > 1000 * 1024 * 1024 {
                issues.push("Instagram Reels max size is 1 GB.".into());
            }
        }
        Platform::Tiktok => {
            if probe.duration_sec < 3.0 || probe.duration_sec > 600.0 {
                issues.push(format!(
                    "TikTok Content Posting API supports 3s-600s videos (got {:.1}s).",
                    probe.duration_sec
                ));
            }
            if !probe.is_vertical() {
                issues.push(format!(
                    "TikTok performs far better in 9:16 vertical (got {}x{}).",
                    probe.width, probe.height
                ));
            }
        }
        Platform::Facebook => {
            if probe.duration_sec < 3.0 {
                issues.push("Facebook Reels/Videos require >= 3s duration.".into());
            }
        }
        Platform::Threads => {
            if probe.duration_sec > 300.0 {
                issues.push(format!(
                    "Threads API video max duration is 5 minutes / 300s (got {:.1}s). Trim clip or post text-only.",
                    probe.duration_sec
                ));
            }
            if probe.size_bytes > 1000 * 1024 * 1024 {
                issues.push("Threads API video max file size is 1 GB.".into());
            }
        }
    }

    issues
}
