use crate::captions::parse_srt;
use crate::config::{AppConfig, SecretStore};
use crate::db::Database;
use crate::media::validate_for_platform_with_short;
use crate::models::{
    Platform, PlatformCredentialStatus, PlatformPayload, PreflightCheckItem, PreflightReport,
    PreflightStatus, VideoProbe,
};
use crate::scheduler::ScheduleRequest;
use chrono::{DateTime, Duration, Utc};
use regex::Regex;
use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)https?://[^\s<>()]+").expect("valid URL regex"))
}

fn hashtag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(?:^|\s)#[a-z0-9_\u{00C0}-\u{024F}]+").expect("valid hashtag regex"))
}

fn count_unique_urls(text: &str) -> usize {
    let mut seen = HashSet::new();
    for m in url_regex().find_iter(text) {
        let cleaned = m
            .as_str()
            .trim_end_matches(['.', ',', '!', '?', ';', ':', ')']);
        if !cleaned.is_empty() {
            seen.insert(cleaned.to_ascii_lowercase());
        }
    }
    seen.len()
}

fn count_hashtags(text: &str) -> usize {
    hashtag_regex().find_iter(text).count()
}

fn worst_status(a: PreflightStatus, b: PreflightStatus) -> PreflightStatus {
    use PreflightStatus::*;
    match (a, b) {
        (Blocked, _) | (_, Blocked) => Blocked,
        (NeedsAttention, _) | (_, NeedsAttention) => NeedsAttention,
        _ => Ready,
    }
}

fn daily_quota_limits(platform: Platform) -> (usize, usize) {
    // Returns (warning_threshold, hard_cap_24h) based on 2025-2026 platform publishing API limits.
    match platform {
        Platform::Instagram => (45, 50),
        Platform::Tiktok => (12, 15),
        Platform::Threads => (220, 250),
        Platform::Youtube => (90, 100),
        Platform::Facebook => (45, 50),
    }
}

/// Runs deterministic Smart Preflight checks before a user schedules or publishes content:
/// character/hashtag/link rules, OAuth token expiry vs schedule time, local files & R2 staging,
/// 24-hour API quota usage, technical video compliance, and optional subtitle reading speed (CPS).
pub fn run_publishing_preflight(
    req: &ScheduleRequest,
    cfg: &AppConfig,
    db: &Database,
    srt_content: Option<&str>,
    probe: Option<&VideoProbe>,
) -> PreflightReport {
    let statuses = SecretStore::status_report(cfg);
    run_publishing_preflight_with_statuses(req, cfg, db, &statuses, srt_content, probe, Utc::now())
}

pub fn run_publishing_preflight_with_statuses(
    req: &ScheduleRequest,
    _cfg: &AppConfig,
    db: &Database,
    statuses: &[PlatformCredentialStatus],
    srt_content: Option<&str>,
    probe: Option<&VideoProbe>,
    now: DateTime<Utc>,
) -> PreflightReport {
    let platform = req.payload.platform();
    let mut checks: Vec<PreflightCheckItem> = vec![
        // 1. Copy, hashtag, and URL rules.
        check_copy_rules(&req.payload),
        // 2. OAuth credential & token expiry vs scheduled_for.
        check_oauth_credentials(platform, req.scheduled_for, statuses, now),
        // 3. Local media files & R2 staging readiness.
        check_media_and_r2(req, statuses, now),
        // 4. 24-hour rolling API publishing quota check (evaluated relative to scheduled_for).
        check_daily_quota(platform, db, req.scheduled_for, now),
    ];

    // 5. Video technical compliance (when probed).
    if let Some(p) = probe {
        let is_short = matches!(&req.payload, PlatformPayload::Youtube(yt) if yt.is_short);
        let fb_as_reel = matches!(&req.payload, PlatformPayload::Facebook(fb) if fb.as_reel);
        checks.push(check_video_specs(platform, p, is_short, fb_as_reel));
    }

    // 6. Optional subtitle reading speed (CPS) check.
    if let Some(raw_srt) = srt_content.map(str::trim).filter(|s| !s.is_empty()) {
        checks.push(check_subtitle_cps(raw_srt));
    }

    let overall_status = checks
        .iter()
        .fold(PreflightStatus::Ready, |acc, item| worst_status(acc, item.status));

    PreflightReport {
        platform,
        overall_status,
        checks,
    }
}

fn check_copy_rules(payload: &PlatformPayload) -> PreflightCheckItem {
    match payload {
        PlatformPayload::Youtube(yt) => {
            let trimmed_title = yt.title.trim();
            let title_len = trimmed_title.chars().count();
            let base_desc_len = yt.description.chars().count();
            // YouTube client appends "\n\n#Shorts" to description (never to snippet.title) when missing.
            let shorts_desc_extra = if yt.is_short
                && !trimmed_title.to_ascii_lowercase().contains("#shorts")
                && !yt.description.to_ascii_lowercase().contains("#shorts")
            {
                if yt.description.trim().is_empty() {
                    "#Shorts".len()
                } else {
                    "\n\n#Shorts".len()
                }
            } else {
                0
            };
            let desc_len = base_desc_len.saturating_add(shorts_desc_extra);
            let tags_len = crate::seo::youtube_tags_char_count(&yt.tags);

            if title_len == 0 {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::Blocked,
                    title: "YouTube title is empty".into(),
                    detail: "Enter a video title before publishing or scheduling.".into(),
                    action: None,
                };
            }
            if title_len > 100 {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::Blocked,
                    title: format!("YouTube title exceeds 100 chars ({title_len}/100)"),
                    detail: "Shorten the title to 100 characters or fewer so YouTube Data API accepts it.".into(),
                    action: None,
                };
            }
            if desc_len > 5000 {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::Blocked,
                    title: format!("YouTube description exceeds 5000 chars ({desc_len}/5000)"),
                    detail: "Trim the description to <= 5000 characters (accounting for #Shorts tag when enabled).".into(),
                    action: None,
                };
            }
            if tags_len > 500 {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::Blocked,
                    title: format!("YouTube tags exceed 500 chars ({tags_len}/500)"),
                    detail: "Remove a few tags so the combined tag length stays within 500 characters.".into(),
                    action: None,
                };
            }
            if title_len > 70 {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::NeedsAttention,
                    title: format!("Title may truncate on mobile ({title_len}/100 chars)"),
                    detail: "Keep the main hook within the first 60-70 characters for mobile feed readability.".into(),
                    action: None,
                };
            }
            PreflightCheckItem {
                id: "copy_limits".into(),
                status: PreflightStatus::Ready,
                title: "Copy & metadata limits OK".into(),
                detail: format!("Title {title_len}/100, description {desc_len}/5000, tags {tags_len}/500."),
                action: None,
            }
        }
        PlatformPayload::Instagram(ig) => {
            let len = ig.caption.chars().count();
            let tags = count_hashtags(&ig.caption);
            if len > 2200 {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::Blocked,
                    title: format!("Instagram caption exceeds 2200 chars ({len}/2200)"),
                    detail: "Shorten caption to <= 2200 characters.".into(),
                    action: None,
                };
            }
            if tags > 30 {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::Blocked,
                    title: format!("Instagram hashtag limit exceeded ({tags}/30)"),
                    detail: "Instagram Graph API allows at most 30 hashtags per caption.".into(),
                    action: None,
                };
            }
            PreflightCheckItem {
                id: "copy_limits".into(),
                status: PreflightStatus::Ready,
                title: "Instagram caption limits OK".into(),
                detail: format!("Caption {len}/2200 chars, {tags}/30 hashtags."),
                action: None,
            }
        }
        PlatformPayload::Tiktok(tt) => {
            let len = tt.caption.chars().count();
            if len > 2000 {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::Blocked,
                    title: format!("TikTok caption exceeds 2000 chars ({len}/2000)"),
                    detail: "Shorten caption to <= 2000 characters for TikTok Content Posting API.".into(),
                    action: None,
                };
            }
            PreflightCheckItem {
                id: "copy_limits".into(),
                status: PreflightStatus::Ready,
                title: "TikTok caption limits OK".into(),
                detail: format!("Caption {len}/2000 chars."),
                action: None,
            }
        }
        PlatformPayload::Facebook(fb) => {
            let len = fb.description.chars().count();
            if len > 5000 {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::Blocked,
                    title: format!("Facebook description exceeds 5000 chars ({len}/5000)"),
                    detail: "Trim the description to <= 5000 characters.".into(),
                    action: None,
                };
            }
            PreflightCheckItem {
                id: "copy_limits".into(),
                status: PreflightStatus::Ready,
                title: "Facebook copy limits OK".into(),
                detail: format!("Description {len}/5000 chars."),
                action: None,
            }
        }
        PlatformPayload::Threads(th) => {
            let mut parts: Vec<(usize, &str)> = Vec::with_capacity(1 + th.extra_posts.len());
            parts.push((1, th.text.as_str()));
            for (idx, extra) in th.extra_posts.iter().enumerate() {
                parts.push((idx + 2, extra.as_str()));
            }
            if th.text.trim().is_empty() && !th.attach_video {
                return PreflightCheckItem {
                    id: "copy_limits".into(),
                    status: PreflightStatus::Blocked,
                    title: "Threads post text is empty".into(),
                    detail: "Write text or attach a video before publishing to Threads.".into(),
                    action: None,
                };
            }
            for (part_no, body) in &parts {
                let len = body.chars().count();
                if len > 500 {
                    return PreflightCheckItem {
                        id: "copy_limits".into(),
                        status: PreflightStatus::Blocked,
                        title: format!("Threads part #{part_no} exceeds 500 chars ({len}/500)"),
                        detail: "Split long text across thread replies so each part is <= 500 characters.".into(),
                        action: None,
                    };
                }
                let unique_urls = count_unique_urls(body);
                if unique_urls > 5 {
                    return PreflightCheckItem {
                        id: "copy_limits".into(),
                        status: PreflightStatus::Blocked,
                        title: format!(
                            "Threads part #{part_no} has {unique_urls} unique links (max 5)"
                        ),
                        detail: "Threads API rejects posts with more than 5 unique URLs in a single post.".into(),
                        action: None,
                    };
                }
            }
            PreflightCheckItem {
                id: "copy_limits".into(),
                status: PreflightStatus::Ready,
                title: "Threads copy & link limits OK".into(),
                detail: format!("{} post part(s), all within 500 chars and <= 5 unique links.", parts.len()),
                action: None,
            }
        }
    }
}

fn check_oauth_credentials(
    platform: Platform,
    scheduled_for: DateTime<Utc>,
    statuses: &[PlatformCredentialStatus],
    now: DateTime<Utc>,
) -> PreflightCheckItem {
    let key = platform.as_str();
    let status_opt = statuses.iter().find(|s| s.platform.eq_ignore_ascii_case(key));
    let Some(st) = status_opt else {
        return PreflightCheckItem {
            id: "oauth_credentials".into(),
            status: PreflightStatus::Blocked,
            title: format!("{} account is not connected", platform.display_name()),
            detail: "Connect OAuth credentials in Settings -> Accounts before publishing.".into(),
            action: Some("open_settings_accounts".into()),
        };
    };

    if !st.has_token || !st.configured {
        return PreflightCheckItem {
            id: "oauth_credentials".into(),
            status: PreflightStatus::Blocked,
            title: if !st.has_token {
                format!("{} OAuth token missing", platform.display_name())
            } else {
                format!("{} account configuration incomplete", platform.display_name())
            },
            detail: if !st.details.trim().is_empty() {
                st.details.clone()
            } else {
                "Connect OAuth credentials and required account IDs in Settings -> Accounts before publishing.".into()
            },
            action: Some("open_settings_accounts".into()),
        };
    }

    if let Some(ref exp_str) = st.expires_at {
        if let Ok(exp_dt) = DateTime::parse_from_rfc3339(exp_str.trim()) {
            let exp_utc = exp_dt.with_timezone(&Utc);
            if exp_utc <= now {
                return PreflightCheckItem {
                    id: "oauth_credentials".into(),
                    status: PreflightStatus::Blocked,
                    title: format!("{} OAuth token has expired", platform.display_name()),
                    detail: "Reconnect this account in Settings -> Accounts before publishing.".into(),
                    action: Some("open_settings_accounts".into()),
                };
            }
            if exp_utc <= scheduled_for {
                return PreflightCheckItem {
                    id: "oauth_credentials".into(),
                    status: PreflightStatus::NeedsAttention,
                    title: format!(
                        "{} token expires before scheduled publish time",
                        platform.display_name()
                    ),
                    detail: format!(
                        "Token expires at {}, which is before scheduled slot {}. Reconnect ahead of time.",
                        exp_utc.format("%Y-%m-%d %H:%M UTC"),
                        scheduled_for.format("%Y-%m-%d %H:%M UTC")
                    ),
                    action: Some("open_settings_accounts".into()),
                };
            }
        }
    }

    PreflightCheckItem {
        id: "oauth_credentials".into(),
        status: PreflightStatus::Ready,
        title: format!("{} OAuth credentials ready", platform.display_name()),
        detail: st.mode.clone(),
        action: None,
    }
}

fn check_media_and_r2(
    req: &ScheduleRequest,
    statuses: &[PlatformCredentialStatus],
    now: DateTime<Utc>,
) -> PreflightCheckItem {
    let platform = req.payload.platform();
    let needs_video = match &req.payload {
        PlatformPayload::Threads(th) => th.attach_video,
        _ => true,
    };

    if needs_video {
        let vpath = req.local_video_path.trim();
        let vp = Path::new(vpath);
        if vpath.is_empty() {
            return PreflightCheckItem {
                id: "media_and_r2".into(),
                status: PreflightStatus::Blocked,
                title: "Local video file not found".into(),
                detail: "Select or render a video file first.".into(),
                action: None,
            };
        }
        if let Err(msg) = crate::path_safety::reject_unsafe_local_path(vp, "video", true) {
            return PreflightCheckItem {
                id: "media_and_r2".into(),
                status: PreflightStatus::Blocked,
                title: "Unsafe video file path".into(),
                detail: msg,
                action: None,
            };
        }
        let Ok(meta) = std::fs::metadata(vp) else {
            return PreflightCheckItem {
                id: "media_and_r2".into(),
                status: PreflightStatus::Blocked,
                title: "Local video file not found".into(),
                detail: format!(
                    "File does not exist on disk: {}",
                    crate::http::redact_local_paths(vpath)
                ),
                action: None,
            };
        };
        if !meta.is_file() {
            return PreflightCheckItem {
                id: "media_and_r2".into(),
                status: PreflightStatus::Blocked,
                title: "Local video path is not a file".into(),
                detail: format!(
                    "Path is not a regular file: {}",
                    crate::http::redact_local_paths(vpath)
                ),
                action: None,
            };
        }
        if meta.len() == 0 {
            return PreflightCheckItem {
                id: "media_and_r2".into(),
                status: PreflightStatus::Blocked,
                title: "Local video file is empty (0 bytes)".into(),
                detail: format!(
                    "Video file is 0 bytes and cannot be uploaded: {}",
                    crate::http::redact_local_paths(vpath)
                ),
                action: None,
            };
        }
    }

    if let PlatformPayload::Youtube(yt) = &req.payload {
        if let Some(ref thumb) = yt.thumbnail_path {
            let trimmed = thumb.trim();
            if !trimmed.is_empty() {
                let tp = Path::new(trimmed);
                if let Err(msg) = crate::path_safety::reject_unsafe_local_path(tp, "thumbnail", true) {
                    return PreflightCheckItem {
                        id: "media_and_r2".into(),
                        status: PreflightStatus::Blocked,
                        title: "Unsafe thumbnail file path".into(),
                        detail: msg,
                        action: None,
                    };
                }
                match std::fs::metadata(tp) {
                    Ok(m) if m.is_file() && m.len() > 0 => {}
                    Ok(_) => {
                        return PreflightCheckItem {
                            id: "media_and_r2".into(),
                            status: PreflightStatus::NeedsAttention,
                            title: "Thumbnail file is empty".into(),
                            detail: format!(
                                "Selected thumbnail is empty (0 bytes): {}",
                                crate::http::redact_local_paths(trimmed)
                            ),
                            action: None,
                        };
                    }
                    Err(_) => {
                        return PreflightCheckItem {
                            id: "media_and_r2".into(),
                            status: PreflightStatus::NeedsAttention,
                            title: "Thumbnail file not found".into(),
                            detail: format!(
                                "Selected thumbnail is missing: {}",
                                crate::http::redact_local_paths(trimmed)
                            ),
                            action: None,
                        };
                    }
                }
            }
        }
        if let Some(ref srt) = yt.caption_srt_path {
            let trimmed = srt.trim();
            if !trimmed.is_empty() {
                let sp = Path::new(trimmed);
                if let Err(msg) = crate::path_safety::reject_unsafe_local_path(sp, "caption SRT", true) {
                    return PreflightCheckItem {
                        id: "media_and_r2".into(),
                        status: PreflightStatus::Blocked,
                        title: "Unsafe caption SRT path".into(),
                        detail: msg,
                        action: None,
                    };
                }
                match std::fs::metadata(sp) {
                    Ok(m) if m.is_file() && m.len() > 0 => {}
                    Ok(_) => {
                        return PreflightCheckItem {
                            id: "media_and_r2".into(),
                            status: PreflightStatus::NeedsAttention,
                            title: "Caption SRT file is empty".into(),
                            detail: format!(
                                "Selected caption file is empty (0 bytes): {}",
                                crate::http::redact_local_paths(trimmed)
                            ),
                            action: None,
                        };
                    }
                    Err(_) => {
                        return PreflightCheckItem {
                            id: "media_and_r2".into(),
                            status: PreflightStatus::NeedsAttention,
                            title: "Caption SRT file not found".into(),
                            detail: format!(
                                "Selected caption file is missing: {}",
                                crate::http::redact_local_paths(trimmed)
                            ),
                            action: None,
                        };
                    }
                }
            }
        }
    }

    let is_future_queue = req.scheduled_for > now + Duration::minutes(2)
        && (!platform.supports_native_schedule() || req.force_queue);
    let r2_ready = statuses
        .iter()
        .find(|s| s.platform == "cloudflare_r2")
        .map(|s| s.configured)
        .unwrap_or(false);

    // Threads API always requires a public/presigned HTTPS video_url (via Cloudflare R2), even for immediate posts.
    if matches!(&req.payload, PlatformPayload::Threads(th) if th.attach_video) && !r2_ready {
        return PreflightCheckItem {
            id: "media_and_r2".into(),
            status: PreflightStatus::Blocked,
            title: "Threads video posts require Cloudflare R2".into(),
            detail: "Meta Threads API requires an HTTPS video_url. Configure Cloudflare R2 in Settings -> Advanced & Automation or publish text-only.".into(),
            action: Some("open_settings_storage".into()),
        };
    }

    // Facebook native scheduled_publish_time enforces [10 minutes .. 29 days (Reels) / 180 days (Page Video)].
    if let PlatformPayload::Facebook(fb) = &req.payload {
        if req.scheduled_for > now + Duration::minutes(2) && !req.force_queue {
            let max_days = if fb.as_reel { 29 } else { 180 };
            if req.scheduled_for < now + Duration::minutes(10)
                || req.scheduled_for > now + Duration::days(max_days)
            {
                return PreflightCheckItem {
                    id: "media_and_r2".into(),
                    status: PreflightStatus::Blocked,
                    title: format!("Facebook schedule outside 10m..{max_days}d window"),
                    detail: format!(
                        "Facebook native scheduling requires a slot between 10 minutes and {max_days} days in the future (or publish immediately)."
                    ),
                    action: None,
                };
            }
        }
    }

    if is_future_queue && needs_video && !r2_ready {
        return PreflightCheckItem {
            id: "media_and_r2".into(),
            status: PreflightStatus::NeedsAttention,
            title: "Cloudflare R2 staging not configured".into(),
            detail: "Remote cloud queue publishing for future non-native slots requires Cloudflare R2, or keep KanalCast open on this PC at publish time.".into(),
            action: Some("open_settings_storage".into()),
        };
    }

    PreflightCheckItem {
        id: "media_and_r2".into(),
        status: PreflightStatus::Ready,
        title: if needs_video {
            "Media & staging ready".into()
        } else {
            "Text-only post ready (no video upload required)".into()
        },
        detail: if needs_video {
            "Local media file verified on disk.".into()
        } else {
            "Threads text post will publish directly without R2 staging.".into()
        },
        action: None,
    }
}

fn check_daily_quota(
    platform: Platform,
    db: &Database,
    scheduled_for: DateTime<Utc>,
    now: DateTime<Utc>,
) -> PreflightCheckItem {
    let reference = if scheduled_for > now {
        scheduled_for
    } else {
        now
    };
    let since = reference - Duration::hours(24);
    let count = db
        .count_jobs_in_24h_window(platform, since, reference)
        .unwrap_or(0);
    let (warn_at, cap) = daily_quota_limits(platform);
    if count >= cap {
        PreflightCheckItem {
            id: "api_quota_24h".into(),
            status: PreflightStatus::Blocked,
            title: format!("24h API quota reached ({count}/{cap})"),
            detail: format!(
                "{} allows ~{cap} API publishes per rolling 24 hours. Schedule into the next 24h window.",
                platform.display_name()
            ),
            action: None,
        }
    } else if count >= warn_at {
        PreflightCheckItem {
            id: "api_quota_24h".into(),
            status: PreflightStatus::NeedsAttention,
            title: format!("Approaching 24h API quota ({count}/{cap})"),
            detail: "Spread remaining scheduled posts further apart to avoid rate limiting.".into(),
            action: None,
        }
    } else {
        PreflightCheckItem {
            id: "api_quota_24h".into(),
            status: PreflightStatus::Ready,
            title: format!("24h API quota healthy ({count}/{cap})"),
            detail: "Well below rolling 24-hour publishing limit.".into(),
            action: None,
        }
    }
}

fn check_video_specs(
    platform: Platform,
    probe: &VideoProbe,
    is_short: bool,
    fb_as_reel: bool,
) -> PreflightCheckItem {
    let mut issues = validate_for_platform_with_short(probe, platform, is_short);
    if platform == Platform::Facebook && fb_as_reel && probe.duration_sec > 90.0 {
        issues.push(format!(
            "Facebook Reels max duration is 90s (video is {:.1}s). Disable 'Publish as Reel' or trim the clip.",
            probe.duration_sec
        ));
    }
    if issues.is_empty() {
        return PreflightCheckItem {
            id: "video_specs".into(),
            status: PreflightStatus::Ready,
            title: format!(
                "Video specs compliant ({}x{}, {:.1}s, {})",
                probe.width, probe.height, probe.duration_sec, probe.video_codec
            ),
            detail: "Resolution, codec, and duration match target platform rules.".into(),
            action: None,
        };
    }

    let is_hard_block = probe.duration_sec <= 0.0
        || (platform == Platform::Youtube && is_short && probe.duration_sec > 180.0)
        || (platform == Platform::Instagram && (probe.duration_sec < 3.0 || probe.duration_sec > 90.0))
        || (platform == Platform::Facebook && fb_as_reel && probe.duration_sec > 90.0)
        || (platform == Platform::Threads && probe.duration_sec > 300.0);

    PreflightCheckItem {
        id: "video_specs".into(),
        status: if is_hard_block {
            PreflightStatus::Blocked
        } else {
            PreflightStatus::NeedsAttention
        },
        title: format!("{} video spec issue(s) detected", issues.len()),
        detail: issues.join(" | "),
        action: None,
    }
}

fn check_subtitle_cps(raw_srt: &str) -> PreflightCheckItem {
    let cues = parse_srt(raw_srt);
    if cues.is_empty() {
        return PreflightCheckItem {
            id: "subtitle_cps".into(),
            status: PreflightStatus::Ready,
            title: "No subtitle cues to check".into(),
            detail: "Subtitle text is empty or contains no timed cues.".into(),
            action: None,
        };
    }

    let mut fast_cues = 0usize;
    let mut peak_cps = 0.0_f64;
    for cue in &cues {
        let dur = (cue.end_sec - cue.start_sec).max(0.25);
        let chars = cue
            .text
            .chars()
            .filter(|c| !c.is_whitespace())
            .count() as f64;
        let cps = chars / dur;
        if cps > peak_cps {
            peak_cps = cps;
        }
        if cps > 22.0 {
            fast_cues += 1;
        }
    }
    let ratio = (fast_cues as f64) / (cues.len() as f64);
    if ratio > 0.15 {
        PreflightCheckItem {
            id: "subtitle_cps".into(),
            status: PreflightStatus::NeedsAttention,
            title: format!("Fast subtitle pace ({fast_cues}/{} cues > 22 CPS)", cues.len()),
            detail: format!(
                "Peak reading speed is {:.1} chars/sec. Split dense lines so viewers can read comfortably on mobile.",
                peak_cps
            ),
            action: None,
        }
    } else {
        PreflightCheckItem {
            id: "subtitle_cps".into(),
            status: PreflightStatus::Ready,
            title: format!("Subtitle reading speed OK (peak {:.1} CPS)", peak_cps),
            detail: format!("Checked {} subtitle cues.", cues.len()),
            action: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        InstagramOptions, JobStatus, ScheduledJob, ThreadsOptions, YoutubeOptions,
    };
    use uuid::Uuid;

    fn dummy_status(platform: &str, has_token: bool, expires_at: Option<String>) -> PlatformCredentialStatus {
        PlatformCredentialStatus {
            platform: platform.into(),
            configured: has_token,
            has_token,
            mode: "OAuth Ready".into(),
            details: String::new(),
            expires_at,
            token_lifecycle: None,
        }
    }

    fn temp_video_file() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("kanalcast-preflight-{}.mp4", Uuid::new_v4()));
        std::fs::write(&p, b"mp4").unwrap();
        p
    }

    #[test]
    fn threads_blocks_more_than_five_unique_links() {
        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        let req = ScheduleRequest {
            project_id: None,
            local_video_path: String::new(),
            scheduled_for: now,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: "Check https://a.com https://b.com https://c.com https://d.com https://e.com https://f.com".into(),
                attach_video: false,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: vec![],
                is_made_with_ai: false,
            }),
            force_queue: false,
        };
        let statuses = vec![dummy_status("threads", true, None)];
        let report = run_publishing_preflight_with_statuses(
            &req,
            &AppConfig::default(),
            &db,
            &statuses,
            None,
            None,
            now,
        );
        assert_eq!(report.overall_status, PreflightStatus::Blocked);
        assert!(report
            .checks
            .iter()
            .any(|c| c.id == "copy_limits" && c.status == PreflightStatus::Blocked));
    }

    #[test]
    fn instagram_blocks_when_24h_quota_cap_is_reached() {
        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        let vid = temp_video_file();
        for i in 0..50 {
            let job = ScheduledJob {
                id: format!("ig-job-{i}"),
                project_id: None,
                profile_id: "default".into(),
                platform: Platform::Instagram,
                status: JobStatus::Published,
                scheduled_for: now - Duration::hours(1),
                local_video_path: Some(vid.to_string_lossy().into_owned()),
                r2_object_key: None,
                remote_video_url: None,
                payload: PlatformPayload::Instagram(InstagramOptions {
                    caption: "Hello".into(),
                    share_to_feed: true,
                    cover_url: None,
                    thumb_offset_ms: None,
                    is_trial_reel: false,
                    is_ai_generated: false,
                    first_comment: None,
                }),
                remote_post_id: Some(format!("post-{i}")),
                release_url: None,
                error_message: None,
                error_category: None,
                idempotency_key: None,
                attempts: 1,
                created_at: now - Duration::hours(2),
                updated_at: now - Duration::minutes(30),
            };
            db.upsert_job(&job).unwrap();
        }

        let req = ScheduleRequest {
            project_id: None,
            local_video_path: vid.to_string_lossy().into_owned(),
            scheduled_for: now,
            payload: PlatformPayload::Instagram(InstagramOptions {
                caption: "New Reel #demo".into(),
                share_to_feed: true,
                cover_url: None,
                thumb_offset_ms: None,
                is_trial_reel: false,
                is_ai_generated: false,
                first_comment: None,
            }),
            force_queue: false,
        };
        let statuses = vec![dummy_status("instagram", true, None)];
        let report = run_publishing_preflight_with_statuses(
            &req,
            &AppConfig::default(),
            &db,
            &statuses,
            None,
            None,
            now,
        );
        let _ = std::fs::remove_file(&vid);
        assert_eq!(report.overall_status, PreflightStatus::Blocked);
        assert!(report
            .checks
            .iter()
            .any(|c| c.id == "api_quota_24h" && c.status == PreflightStatus::Blocked));
    }

    #[test]
    fn token_expiring_before_future_schedule_triggers_attention() {
        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        let vid = temp_video_file();
        let req = ScheduleRequest {
            project_id: None,
            local_video_path: vid.to_string_lossy().into_owned(),
            scheduled_for: now + Duration::days(10),
            payload: PlatformPayload::Youtube(YoutubeOptions {
                title: "Clean short title".into(),
                description: "Description".into(),
                tags: vec!["rust".into()],
                category_id: "27".into(),
                default_language: "id".into(),
                privacy_status: "public".into(),
                made_for_kids: false,
                contains_synthetic_media: false,
                thumbnail_path: None,
                caption_srt_path: None,
                playlist_id: None,
                publish_at: None,
                is_short: false,
                related_video_id: None,
                first_comment: None,
            }),
            force_queue: false,
        };
        let exp = (now + Duration::days(3)).to_rfc3339();
        let statuses = vec![dummy_status("youtube", true, Some(exp))];
        let report = run_publishing_preflight_with_statuses(
            &req,
            &AppConfig::default(),
            &db,
            &statuses,
            None,
            None,
            now,
        );
        let _ = std::fs::remove_file(&vid);
        assert_eq!(report.overall_status, PreflightStatus::NeedsAttention);
        assert!(report
            .checks
            .iter()
            .any(|c| c.id == "oauth_credentials" && c.status == PreflightStatus::NeedsAttention));
    }

    #[test]
    fn high_cps_subtitles_flag_needs_attention() {
        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        let fast_srt = "1\n00:00:00,000 --> 00:00:01,000\nThisSubtitleLineHasFarTooManyCharactersForASingleSecondOfPlayback\n";
        let req = ScheduleRequest {
            project_id: None,
            local_video_path: String::new(),
            scheduled_for: now,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: "Clean post".into(),
                attach_video: false,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: vec![],
                is_made_with_ai: true,
            }),
            force_queue: false,
        };
        let statuses = vec![dummy_status("threads", true, None)];
        let report = run_publishing_preflight_with_statuses(
            &req,
            &AppConfig::default(),
            &db,
            &statuses,
            Some(fast_srt),
            None,
            now,
        );
        assert_eq!(report.overall_status, PreflightStatus::NeedsAttention);
        assert!(report
            .checks
            .iter()
            .any(|c| c.id == "subtitle_cps" && c.status == PreflightStatus::NeedsAttention));
    }

    #[test]
    fn preflight_blocks_unconfigured_account_immediate_threads_video_and_fb_window() {
        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        let vid = temp_video_file();

        // 1. Missing META_PAGE_ID (configured=false, has_token=true) must block.
        let fb_req = ScheduleRequest {
            project_id: None,
            local_video_path: vid.to_string_lossy().into_owned(),
            scheduled_for: now + Duration::minutes(5),
            payload: PlatformPayload::Facebook(crate::models::FacebookOptions {
                title: "FB Video".into(),
                description: "Desc".into(),
                as_reel: true,
                scheduled_publish_time: None,
                first_comment: None,
            }),
            force_queue: false,
        };
        let mut partial_fb = dummy_status("facebook", true, None);
        partial_fb.configured = false;
        let rep = run_publishing_preflight_with_statuses(
            &fb_req,
            &AppConfig::default(),
            &db,
            &[partial_fb],
            None,
            None,
            now,
        );
        assert!(rep
            .checks
            .iter()
            .any(|c| c.id == "oauth_credentials" && c.status == PreflightStatus::Blocked));
        assert!(rep
            .checks
            .iter()
            .any(|c| c.id == "media_and_r2" && c.status == PreflightStatus::Blocked));

        // 2. Immediate Threads video without R2 must block.
        let th_req = ScheduleRequest {
            project_id: None,
            local_video_path: vid.to_string_lossy().into_owned(),
            scheduled_for: now,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: String::new(),
                attach_video: true,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: vec![],
                is_made_with_ai: false,
            }),
            force_queue: false,
        };
        let rep_th = run_publishing_preflight_with_statuses(
            &th_req,
            &AppConfig::default(),
            &db,
            &[dummy_status("threads", true, None)],
            None,
            None,
            now,
        );
        assert!(rep_th
            .checks
            .iter()
            .any(|c| c.id == "media_and_r2" && c.status == PreflightStatus::Blocked));

        // 3. TikTok caption > 2000 chars must block.
        let tt_req = ScheduleRequest {
            project_id: None,
            local_video_path: vid.to_string_lossy().into_owned(),
            scheduled_for: now,
            payload: PlatformPayload::Tiktok(crate::models::TiktokOptions {
                caption: "a".repeat(2005),
                post_mode: "UPLOAD".into(),
                privacy_level: "PUBLIC_TO_EVERYONE".into(),
                disable_duet: false,
                disable_comment: false,
                disable_stitch: false,
                is_aigc: false,
                cover_timestamp_ms: None,
            }),
            force_queue: false,
        };
        let rep_tt = run_publishing_preflight_with_statuses(
            &tt_req,
            &AppConfig::default(),
            &db,
            &[dummy_status("tiktok", true, None)],
            None,
            None,
            now,
        );
        assert!(rep_tt
            .checks
            .iter()
            .any(|c| c.id == "copy_limits" && c.status == PreflightStatus::Blocked));

        let _ = std::fs::remove_file(&vid);
    }

    #[test]
    fn shorts_95_char_title_is_not_false_blocked_and_zero_byte_or_unc_blocks() {
        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        let vid = temp_video_file();
        let title_95 = "A".repeat(95);
        let req = ScheduleRequest {
            project_id: None,
            local_video_path: vid.to_string_lossy().into_owned(),
            scheduled_for: now,
            payload: PlatformPayload::Youtube(YoutubeOptions {
                title: title_95,
                description: "Short description".into(),
                tags: vec![],
                category_id: "27".into(),
                default_language: "en".into(),
                privacy_status: "public".into(),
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
            force_queue: false,
        };
        let rep = run_publishing_preflight_with_statuses(
            &req,
            &AppConfig::default(),
            &db,
            &[dummy_status("youtube", true, None)],
            None,
            None,
            now,
        );
        // 95 chars must NOT be Blocked (only NeedsAttention for >70 mobile truncation).
        assert!(rep
            .checks
            .iter()
            .any(|c| c.id == "copy_limits" && c.status == PreflightStatus::NeedsAttention));

        // 0-byte video file must Block.
        let zero_vid = std::env::temp_dir().join(format!("kanalcast-zero-{}.mp4", Uuid::new_v4()));
        std::fs::write(&zero_vid, b"").unwrap();
        let mut zero_req = req.clone();
        zero_req.local_video_path = zero_vid.to_string_lossy().into_owned();
        let rep_zero = run_publishing_preflight_with_statuses(
            &zero_req,
            &AppConfig::default(),
            &db,
            &[dummy_status("youtube", true, None)],
            None,
            None,
            now,
        );
        assert!(rep_zero
            .checks
            .iter()
            .any(|c| c.id == "media_and_r2" && c.status == PreflightStatus::Blocked));

        // UNC path must Block.
        let mut unc_req = req;
        unc_req.local_video_path = r"\\evil-server\share\clip.mp4".into();
        let rep_unc = run_publishing_preflight_with_statuses(
            &unc_req,
            &AppConfig::default(),
            &db,
            &[dummy_status("youtube", true, None)],
            None,
            None,
            now,
        );
        assert!(rep_unc
            .checks
            .iter()
            .any(|c| c.id == "media_and_r2" && c.status == PreflightStatus::Blocked));

        let _ = std::fs::remove_file(&vid);
        let _ = std::fs::remove_file(&zero_vid);
    }

    #[test]
    fn future_scheduled_jobs_count_toward_24h_quota_window() {
        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        let future_slot = now + Duration::days(3);
        let vid = temp_video_file();
        for i in 0..15 {
            let job = ScheduledJob {
                id: format!("tt-future-{i}"),
                project_id: None,
                profile_id: "default".into(),
                platform: Platform::Tiktok,
                status: JobStatus::ScheduledQueue,
                scheduled_for: future_slot - Duration::hours(2),
                local_video_path: Some(vid.to_string_lossy().into_owned()),
                r2_object_key: None,
                remote_video_url: None,
                payload: PlatformPayload::Tiktok(crate::models::TiktokOptions {
                    caption: "Hello".into(),
                    post_mode: "UPLOAD".into(),
                    privacy_level: "PUBLIC_TO_EVERYONE".into(),
                    disable_duet: false,
                    disable_comment: false,
                    disable_stitch: false,
                    is_aigc: false,
                    cover_timestamp_ms: None,
                }),
                remote_post_id: None,
                release_url: None,
                error_message: None,
                error_category: None,
                idempotency_key: None,
                attempts: 0,
                created_at: now,
                updated_at: now,
            };
            db.upsert_job(&job).unwrap();
        }
        let req = ScheduleRequest {
            project_id: None,
            local_video_path: vid.to_string_lossy().into_owned(),
            scheduled_for: future_slot,
            payload: PlatformPayload::Tiktok(crate::models::TiktokOptions {
                caption: "One more".into(),
                post_mode: "UPLOAD".into(),
                privacy_level: "PUBLIC_TO_EVERYONE".into(),
                disable_duet: false,
                disable_comment: false,
                disable_stitch: false,
                is_aigc: false,
                cover_timestamp_ms: None,
            }),
            force_queue: false,
        };
        let rep = run_publishing_preflight_with_statuses(
            &req,
            &AppConfig::default(),
            &db,
            &[dummy_status("tiktok", true, None)],
            None,
            None,
            now,
        );
        let _ = std::fs::remove_file(&vid);
        assert!(rep
            .checks
            .iter()
            .any(|c| c.id == "api_quota_24h" && c.status == PreflightStatus::Blocked));
    }
}
