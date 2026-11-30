use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Youtube,
    Instagram,
    Tiktok,
    Facebook,
    Threads,
}

impl Platform {
    pub fn as_str(&self) -> &'static str {
        match self {
            Platform::Youtube => "youtube",
            Platform::Instagram => "instagram",
            Platform::Tiktok => "tiktok",
            Platform::Facebook => "facebook",
            Platform::Threads => "threads",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Platform::Youtube => "YouTube",
            Platform::Instagram => "Instagram Reels",
            Platform::Tiktok => "TikTok",
            Platform::Facebook => "Facebook Page",
            Platform::Threads => "Threads",
        }
    }

    pub fn all() -> [Platform; 5] {
        [
            Platform::Youtube,
            Platform::Instagram,
            Platform::Tiktok,
            Platform::Facebook,
            Platform::Threads,
        ]
    }

    pub fn supports_native_schedule(&self) -> bool {
        matches!(self, Platform::Youtube | Platform::Facebook)
    }
}

impl std::fmt::Display for Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Platform {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "youtube" | "yt" => Ok(Platform::Youtube),
            "instagram" | "ig" | "reels" => Ok(Platform::Instagram),
            "tiktok" | "tt" => Ok(Platform::Tiktok),
            "facebook" | "fb" => Ok(Platform::Facebook),
            "threads" | "th" => Ok(Platform::Threads),
            other => Err(format!(
                "Unknown platform '{other}'. Expected youtube, instagram, tiktok, facebook, or threads."
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterMarker {
    pub index: usize,
    pub start_sec: f64,
    pub end_sec: f64,
    pub title: String,
    pub narration_excerpt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoProbe {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub duration_sec: f64,
    pub fps: f64,
    pub video_codec: String,
    pub audio_codec: Option<String>,
    pub size_bytes: u64,
    pub bitrate_kbps: u64,
}

impl VideoProbe {
    pub fn is_vertical(&self) -> bool {
        self.height > self.width
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectImport {
    pub id: String,
    pub name: String,
    pub root_dir: String,
    pub master_video_path: Option<String>,
    pub share_video_path: Option<String>,
    pub narration_text: String,
    pub chapters: Vec<ChapterMarker>,
    pub recommended_clips: Vec<ClipPreset>,
    pub probe: Option<VideoProbe>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalCropMode {
    /// Center/offset crop to 9:16 filling the entire vertical frame.
    Crop,
    /// Preserve 16:9 horizontal frame centered over a subtle darkened blurred background.
    PadBlur,
    /// Preserve 16:9 horizontal frame centered over solid `#0B0F1E` studio canvas.
    PadSolid,
}

fn default_karaoke_true() -> bool {
    true
}

fn default_subtitle_style() -> String {
    "karaoke".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipPreset {
    pub id: String,
    pub label: String,
    pub start_sec: f64,
    pub end_sec: f64,
    pub crop_mode: VerticalCropMode,
    /// Horizontal pan offset in [-1.0, 1.0] (0.0 = centered) when using `Crop` mode.
    pub crop_x_offset: f32,
    pub burn_subtitles: bool,
    pub target_lufs: f32,
    pub reason: String,
    /// Opt-in dynamic face & moving-character auto-tracking for 9:16 crop.
    #[serde(default)]
    pub auto_track_face: bool,
    /// Render dynamic word-by-word karaoke `.ASS` captions when `burn_subtitles` is true.
    #[serde(default = "default_karaoke_true")]
    pub karaoke_subtitles: bool,
    /// Subtitle visual preset: `"karaoke"` (Teal), `"amber"`, or `"classic"`.
    #[serde(default = "default_subtitle_style")]
    pub subtitle_style: String,
    /// Optional AI virality / hook score (`0..=100`).
    #[serde(default)]
    pub score: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceTrackKeyframe {
    pub time_sec: f64,
    pub center_x_norm: f32,
    pub confidence: f32,
    pub scene_cut: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FaceTrackResult {
    pub keyframes: Vec<FaceTrackKeyframe>,
    pub frames_analyzed: usize,
    pub face_frames: usize,
    pub scene_cuts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipResult {
    pub output_path: String,
    pub thumbnail_path: Option<String>,
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    #[serde(default)]
    pub face_tracked: bool,
    #[serde(default)]
    pub karaoke_burned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TitleScore {
    pub title: String,
    pub score: u8,
    pub char_count: usize,
    pub mobile_truncated: bool,
    pub strengths: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeoPackage {
    pub primary_title: String,
    pub title_variants: Vec<TitleScore>,
    pub youtube_description: String,
    pub youtube_tags: Vec<String>,
    pub youtube_tags_char_count: usize,
    pub youtube_category_id: String,
    pub default_language: String,
    pub instagram_caption: String,
    pub tiktok_caption: String,
    pub facebook_caption: String,
    #[serde(default)]
    pub threads_post: String,
    pub hashtags: Vec<String>,
    pub srt_subtitles: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YoutubeOptions {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub category_id: String,
    pub default_language: String,
    pub privacy_status: String,
    pub made_for_kids: bool,
    pub contains_synthetic_media: bool,
    pub thumbnail_path: Option<String>,
    pub caption_srt_path: Option<String>,
    pub playlist_id: Option<String>,
    pub publish_at: Option<DateTime<Utc>>,
    /// When true, treats the upload as a vertical YouTube Short (<= 180s, #Shorts, shorts URL).
    #[serde(default)]
    pub is_short: bool,
    /// Optional parent long-form YouTube Video ID to reference in description & Related Video guide.
    #[serde(default)]
    pub related_video_id: Option<String>,
    /// Optional automated first comment posted via YouTube commentThreads.insert after upload.
    #[serde(default)]
    pub first_comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstagramOptions {
    pub caption: String,
    pub share_to_feed: bool,
    pub cover_url: Option<String>,
    pub thumb_offset_ms: Option<u64>,
    pub is_trial_reel: bool,
    pub is_ai_generated: bool,
    #[serde(default)]
    pub first_comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TiktokOptions {
    pub caption: String,
    /// "DIRECT_POST" (requires TikTok app audit) or "UPLOAD" (sends to TikTok mobile Inbox draft).
    pub post_mode: String,
    pub privacy_level: String,
    pub disable_duet: bool,
    pub disable_comment: bool,
    pub disable_stitch: bool,
    pub is_aigc: bool,
    pub cover_timestamp_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FacebookOptions {
    pub title: String,
    pub description: String,
    pub as_reel: bool,
    pub scheduled_publish_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub first_comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadsOptions {
    /// Post copy (Threads API limit: 500 chars).
    pub text: String,
    /// When false, publishes a text-only post with zero Cloudflare R2 requirement.
    /// When true, attaches video (<= 5 min / 1 GB) via temporary Cloudflare R2 HTTPS URL.
    pub attach_video: bool,
    pub topic_tag: Option<String>,
    /// "everyone" | "accounts_you_follow" | "mentioned_only"
    pub reply_control: String,
    /// Optional follow-up replies published sequentially as a thread chain (`reply_to_id`).
    #[serde(default)]
    pub extra_posts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlatformPayload {
    Youtube(YoutubeOptions),
    Instagram(InstagramOptions),
    Tiktok(TiktokOptions),
    Facebook(FacebookOptions),
    Threads(ThreadsOptions),
}

impl PlatformPayload {
    pub fn platform(&self) -> Platform {
        match self {
            PlatformPayload::Youtube(_) => Platform::Youtube,
            PlatformPayload::Instagram(_) => Platform::Instagram,
            PlatformPayload::Tiktok(_) => Platform::Tiktok,
            PlatformPayload::Facebook(_) => Platform::Facebook,
            PlatformPayload::Threads(_) => Platform::Threads,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Draft,
    /// Handed off to the platform's own scheduler (`publishAt` / `scheduled_publish_time`).
    ScheduledNative,
    /// Waiting in local/R2 queue for GitHub Actions cron or local runner.
    ScheduledQueue,
    Publishing,
    Published,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Draft => "draft",
            JobStatus::ScheduledNative => "scheduled_native",
            JobStatus::ScheduledQueue => "scheduled_queue",
            JobStatus::Publishing => "publishing",
            JobStatus::Published => "published",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledJob {
    pub id: String,
    pub project_id: Option<String>,
    pub platform: Platform,
    pub status: JobStatus,
    pub scheduled_for: DateTime<Utc>,
    pub local_video_path: Option<String>,
    /// Temporary R2 object key (auto-deleted after successful publish).
    pub r2_object_key: Option<String>,
    /// Public HTTPS URL served from R2 for Meta/TikTok ingestion.
    pub remote_video_url: Option<String>,
    pub payload: PlatformPayload,
    pub remote_post_id: Option<String>,
    pub release_url: Option<String>,
    pub error_message: Option<String>,
    pub attempts: u32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishOutcome {
    pub platform: Platform,
    pub remote_post_id: String,
    pub release_url: String,
    pub native_scheduled: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoMetricSnapshot {
    pub id: String,
    pub platform: Platform,
    pub remote_post_id: String,
    pub title: String,
    pub published_at: DateTime<Utc>,
    pub captured_at: DateTime<Utc>,
    pub views: u64,
    pub likes: u64,
    pub comments: u64,
    pub shares: u64,
    pub saves: u64,
    pub reach: u64,
    pub watch_time_minutes: f64,
    pub avg_view_duration_sec: f64,
    pub avg_view_percentage: f64,
    pub duration_sec: f64,
    pub subs_gained: i64,
    pub traffic_sources: HashMap<String, f64>,
    pub retention_curve: Vec<RetentionPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetentionPoint {
    /// Percentage through the video: 0.0..=100.0
    pub elapsed_pct: f64,
    /// Remaining audience watch ratio: 0.0..=100.0
    pub watch_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BestTimeSlot {
    pub platform: Platform,
    /// 0 = Monday .. 6 = Sunday
    pub weekday: u8,
    pub weekday_label: String,
    /// Hour in local creator timezone (e.g. WIB UTC+7)
    pub hour_local: u8,
    pub score: f64,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticFinding {
    pub severity: String,
    pub platform: Option<Platform>,
    pub metric: String,
    pub summary: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformSummary {
    pub platform: Platform,
    pub tracked_posts: usize,
    pub total_views: u64,
    pub avg_engagement_rate: f64,
    pub avg_view_percentage: f64,
    pub total_watch_hours: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlgorithmReport {
    pub generated_at: DateTime<Utc>,
    pub timezone: String,
    pub overall_health_score: u8,
    pub platform_summaries: Vec<PlatformSummary>,
    pub best_slots: Vec<BestTimeSlot>,
    pub heatmap_wib: Vec<Vec<f64>>,
    /// Per-platform 7x24 heatmaps keyed by `"youtube" | "instagram" | "tiktok" | "facebook" | "threads"`.
    /// Only populated for platforms backed by real synced channel data, Instagram `online_followers`, or live YouTube Trending.
    #[serde(default)]
    pub platform_heatmaps: HashMap<String, Vec<Vec<f64>>>,
    /// Verifiable source description for each populated platform heatmap (and `"all"`).
    #[serde(default)]
    pub platform_heatmap_sources: HashMap<String, String>,
    /// Realtime 24-hour follower activity array (converted to user's local timezone) from Instagram `online_followers`.
    #[serde(default)]
    pub instagram_online_followers: Option<Vec<u64>>,
    #[serde(default)]
    pub instagram_online_updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub youtube_trending_updated_at: Option<DateTime<Utc>>,
    pub diagnostics: Vec<DiagnosticFinding>,
    pub top_performing: Vec<VideoMetricSnapshot>,
    pub data_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YoutubeTrendingSample {
    pub published_at: DateTime<Utc>,
    pub views_per_hour: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YoutubeTrendingPulse {
    pub region_code: String,
    pub fetched_at: DateTime<Utc>,
    pub samples: Vec<YoutubeTrendingSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendingVideo {
    pub video_id: String,
    pub title: String,
    pub channel_title: String,
    pub published_at: DateTime<Utc>,
    pub duration_sec: f64,
    pub is_short: bool,
    pub views: u64,
    pub likes: u64,
    pub comments: u64,
    pub views_per_hour: f64,
    pub engagement_rate: f64,
    pub category_id: String,
    pub thumbnail_url: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TrendFormatBreakdown {
    pub total_videos: usize,
    pub shorts_count: usize,
    pub longform_count: usize,
    pub shorts_share_pct: f64,
    pub avg_short_duration_sec: f64,
    pub avg_long_duration_sec: f64,
    pub avg_views_per_hour: f64,
    pub top_keywords: Vec<(String, usize)>,
    pub peak_publish_hours: Vec<(u8, usize)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendRadarReport {
    pub region_code: String,
    pub category_id: String,
    pub fetched_at: DateTime<Utc>,
    pub source: String,
    pub breakdown: TrendFormatBreakdown,
    pub videos: Vec<TrendingVideo>,
    #[serde(default)]
    pub ai_insight: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentTemplate {
    pub id: String,
    pub name: String,
    pub category: String,
    pub hook_template: String,
    pub caption_template: String,
    pub hashtags: String,
    pub first_comment_template: String,
    pub crop_mode: VerticalCropMode,
    #[serde(default)]
    pub auto_track_face: bool,
    #[serde(default = "default_karaoke_true")]
    pub karaoke_subtitles: bool,
    #[serde(default = "default_subtitle_style")]
    pub subtitle_style: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformCredentialStatus {
    pub platform: String,
    pub configured: bool,
    pub has_token: bool,
    pub mode: String,
    pub details: String,
    /// RFC3339 token expiration timestamp when reported by the provider OAuth API.
    #[serde(default)]
    pub expires_at: Option<String>,
    /// Auto-detected lifecycle hint: "production" | "testing_7d" | "expires_60d" | "refreshable_60d" | "expires_365d".
    #[serde(default)]
    pub token_lifecycle: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WhisperOfflineModelInfo {
    pub id: String,
    pub label: String,
    pub filename: String,
    pub size_mb: u32,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WhisperStatus {
    /// "offline" | "online"
    pub mode: String,
    pub ready: bool,
    pub engine_installed: bool,
    pub engine_path: String,
    pub active_model_id: String,
    pub active_model_installed: bool,
    pub online_configured: bool,
    pub models: Vec<WhisperOfflineModelInfo>,
}
