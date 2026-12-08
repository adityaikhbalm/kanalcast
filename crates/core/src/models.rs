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
    /// Preserve 16:9 horizontal frame centered over solid `#101318` studio canvas.
    PadSolid,
    /// Split-screen 9:16: zoomed facecam/speaker crop on top, full 16:9 screen/gameplay below.
    SplitTopFace,
    /// Split-screen 9:16: full 16:9 screen/slide on top, zoomed facecam/speaker crop below.
    SplitTopScreen,
}

fn default_karaoke_true() -> bool {
    true
}

fn default_subtitle_style() -> String {
    "cobalt".to_string()
}

fn default_subtitle_font() -> String {
    "Segoe UI".to_string()
}

fn default_subtitle_position() -> String {
    "bottom_safe".to_string()
}

fn default_subtitle_font_size() -> u16 {
    60
}

fn default_subtitle_max_words() -> u8 {
    4
}

fn default_hook_banner_sec() -> f32 {
    3.2
}

fn default_watermark_opacity() -> f32 {
    0.65
}

fn default_watermark_position() -> String {
    "top_right".to_string()
}

fn default_silence_db() -> f32 {
    -34.0
}

fn default_silence_min_sec() -> f32 {
    0.65
}

fn default_bgm_volume() -> f32 {
    0.22
}

fn default_split_face_zoom() -> f32 {
    1.5
}

fn default_output_fps() -> u32 {
    30
}

fn default_hw_encoder() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordTimestamp {
    pub word: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptResult {
    pub srt: String,
    #[serde(default)]
    pub words: Vec<WordTimestamp>,
    #[serde(default)]
    pub engine: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioPeak {
    pub time_sec: f64,
    pub rms_db: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderProgressEvent {
    pub clip_label: String,
    pub percent: u8,
    pub out_time_sec: f64,
    pub total_sec: f64,
    pub speed: String,
    pub stage: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EncoderCapabilities {
    pub available: Vec<String>,
    pub recommended: String,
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
    /// Subtitle visual preset: `"cobalt"` | `"karaoke"` (Teal) | `"amber"` | `"box"` | `"classic"`.
    #[serde(default = "default_subtitle_style")]
    pub subtitle_style: String,
    /// Optional AI virality / hook score (`0..=100`).
    #[serde(default)]
    pub score: Option<u8>,
    /// Subtitle font family (e.g., `"Segoe UI"`, `"Montserrat"`, `"Arial Black"`, `"Impact"`).
    #[serde(default = "default_subtitle_font")]
    pub subtitle_font: String,
    /// Subtitle vertical zone: `"bottom_safe"` | `"middle"` | `"upper_mid"`.
    #[serde(default = "default_subtitle_position")]
    pub subtitle_position: String,
    /// Subtitle font size on 1080x1920 canvas (clamped 36..=92).
    #[serde(default = "default_subtitle_font_size")]
    pub subtitle_font_size: u16,
    /// Maximum words per kinetic subtitle line (1..=6).
    #[serde(default = "default_subtitle_max_words")]
    pub subtitle_max_words: u8,
    /// Optional 3-second opening Hook Title Banner rendered in the top safe zone.
    #[serde(default)]
    pub hook_banner_text: Option<String>,
    /// Duration of the opening Hook Title Banner in seconds (1.0..=8.0).
    #[serde(default = "default_hook_banner_sec")]
    pub hook_banner_sec: f32,
    /// Render a thin top retention progress bar across the clip duration.
    #[serde(default)]
    pub show_progress_bar: bool,
    /// Optional local PNG/WEBP/JPG channel logo watermark overlaid in a safe corner.
    #[serde(default)]
    pub watermark_path: Option<String>,
    /// Watermark opacity in [0.1, 1.0].
    #[serde(default = "default_watermark_opacity")]
    pub watermark_opacity: f32,
    /// Watermark corner: `"top_right"` | `"top_left"` | `"bottom_left"`.
    #[serde(default = "default_watermark_position")]
    pub watermark_position: String,
    /// Optional lightweight closing CTA text overlay during the final ~2.4 seconds.
    #[serde(default)]
    pub outro_cta_text: Option<String>,
    /// Auto jump-cut silence removal via FFmpeg `silencedetect` + timeline/subtitle remapping.
    #[serde(default)]
    pub remove_silence: bool,
    /// Silence detection threshold in dB (default -34.0 dB).
    #[serde(default = "default_silence_db")]
    pub silence_threshold_db: f32,
    /// Minimum pause duration in seconds to jump-cut (default 0.65s).
    #[serde(default = "default_silence_min_sec")]
    pub silence_min_sec: f32,
    /// Studio vocal DSP cleanup (`highpass` + `afftdn` + `acompressor`).
    #[serde(default)]
    pub voice_enhance: bool,
    /// Optional local background music file mixed with automatic voice sidechain ducking.
    #[serde(default)]
    pub bgm_path: Option<String>,
    /// Background music baseline volume in [0.05, 0.80] prior to voice ducking.
    #[serde(default = "default_bgm_volume")]
    pub bgm_volume: f32,
    /// Horizontal focus offset [-1.0, 1.0] for facecam crop in Split-Screen modes.
    #[serde(default)]
    pub split_face_x_offset: f32,
    /// Vertical focus offset [-1.0, 1.0] for corner facecam crop in Split-Screen modes.
    #[serde(default)]
    pub split_face_y_offset: f32,
    /// Facecam zoom factor [1.0, 3.2] in Split-Screen modes.
    #[serde(default = "default_split_face_zoom")]
    pub split_face_zoom: f32,
    /// Output frame rate (`30`, `60`, or `0` to match source up to 60fps).
    #[serde(default = "default_output_fps")]
    pub output_fps: u32,
    /// Preferred video encoder: `"auto"` | `"cpu"` | `"nvenc"` | `"qsv"` | `"amf"`.
    #[serde(default = "default_hw_encoder")]
    pub hw_encoder: String,
    /// Optional pre-analyzed or user-adjusted 9:16 Auto-Track keyframes (clip-relative seconds).
    #[serde(default)]
    pub custom_track_keyframes: Option<Vec<FaceTrackKeyframe>>,
    /// Optional non-contiguous Highlight Montage segments stitched in order.
    #[serde(default)]
    pub montage_segments: Option<Vec<MontageSegment>>,
    /// Montage transition style: `"cut"` | `"crossfade"`.
    #[serde(default)]
    pub montage_transition: Option<String>,
    /// Optional override for ONNX subject mode: `"auto"` | `"human_animal"` | `"anime_character"`.
    #[serde(default)]
    pub vision_subject_mode: Option<String>,
    /// Optional override for ONNX tier: `"light"` | `"medium"` | `"heavy"`.
    #[serde(default)]
    pub vision_model_tier: Option<String>,
}

impl Default for ClipPreset {
    fn default() -> Self {
        Self {
            id: "clip-default".into(),
            label: "9:16 Clip".into(),
            start_sec: 0.0,
            end_sec: 35.0,
            crop_mode: VerticalCropMode::PadBlur,
            crop_x_offset: 0.0,
            burn_subtitles: true,
            target_lufs: -14.0,
            reason: String::new(),
            auto_track_face: false,
            karaoke_subtitles: true,
            subtitle_style: default_subtitle_style(),
            score: None,
            subtitle_font: default_subtitle_font(),
            subtitle_position: default_subtitle_position(),
            subtitle_font_size: default_subtitle_font_size(),
            subtitle_max_words: default_subtitle_max_words(),
            hook_banner_text: None,
            hook_banner_sec: default_hook_banner_sec(),
            show_progress_bar: false,
            watermark_path: None,
            watermark_opacity: default_watermark_opacity(),
            watermark_position: default_watermark_position(),
            outro_cta_text: None,
            remove_silence: false,
            silence_threshold_db: default_silence_db(),
            silence_min_sec: default_silence_min_sec(),
            voice_enhance: false,
            bgm_path: None,
            bgm_volume: default_bgm_volume(),
            split_face_x_offset: 0.0,
            split_face_y_offset: 0.0,
            split_face_zoom: default_split_face_zoom(),
            output_fps: default_output_fps(),
            hw_encoder: default_hw_encoder(),
            custom_track_keyframes: None,
            montage_segments: None,
            montage_transition: None,
            vision_subject_mode: None,
            vision_model_tier: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MontageSegment {
    pub start_sec: f64,
    pub end_sec: f64,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MontagePlan {
    pub id: String,
    pub label: String,
    pub reason: String,
    #[serde(default)]
    pub score: Option<u8>,
    #[serde(default)]
    pub transition: String,
    pub segments: Vec<MontageSegment>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExcludedRange {
    pub start_sec: f64,
    pub end_sec: f64,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExcludedMontageHint {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub segments: Vec<ExcludedRange>,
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
    #[serde(default)]
    pub engine_used: String,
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
    #[serde(default)]
    pub encoder_used: String,
    #[serde(default)]
    pub silence_removed_sec: f64,
    #[serde(default)]
    pub voice_enhanced: bool,
    #[serde(default)]
    pub bgm_mixed: bool,
    #[serde(default)]
    pub word_level_synced: bool,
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
    /// Optional timestamped YouTube chapters generated/refined from the video transcript.
    #[serde(default)]
    pub chapters: Option<Vec<ChapterMarker>>,
    /// Optional dedicated YouTube Shorts title refined by AI separately from long-form.
    #[serde(default)]
    pub shorts_title: Option<String>,
    /// Optional dedicated YouTube Shorts description refined by AI.
    #[serde(default)]
    pub shorts_description: Option<String>,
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
    /// Marks the Threads post/video as AI-generated (`is_made_with_ai=true` on Threads API).
    #[serde(default)]
    pub is_made_with_ai: bool,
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

fn default_profile_id() -> String {
    "default".to_string()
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
    /// Ambiguous outcome (network timeout or abrupt crash while publishing).
    /// Requires user verification on the target platform before retrying to prevent duplicate posts.
    NeedsReview,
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
            JobStatus::NeedsReview => "needs_review",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishErrorCategory {
    AuthExpired,
    RateLimited,
    MediaInvalid,
    NetworkAmbiguous,
    QuotaExceeded,
    PermissionDenied,
    Unknown,
}

impl PublishErrorCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            PublishErrorCategory::AuthExpired => "auth_expired",
            PublishErrorCategory::RateLimited => "rate_limited",
            PublishErrorCategory::MediaInvalid => "media_invalid",
            PublishErrorCategory::NetworkAmbiguous => "network_ambiguous",
            PublishErrorCategory::QuotaExceeded => "quota_exceeded",
            PublishErrorCategory::PermissionDenied => "permission_denied",
            PublishErrorCategory::Unknown => "unknown",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auth_expired" => PublishErrorCategory::AuthExpired,
            "rate_limited" => PublishErrorCategory::RateLimited,
            "media_invalid" => PublishErrorCategory::MediaInvalid,
            "network_ambiguous" => PublishErrorCategory::NetworkAmbiguous,
            "quota_exceeded" => PublishErrorCategory::QuotaExceeded,
            "permission_denied" => PublishErrorCategory::PermissionDenied,
            _ => PublishErrorCategory::Unknown,
        }
    }

    pub fn remediation_hint(&self) -> &'static str {
        match self {
            PublishErrorCategory::AuthExpired => "Reconnect OAuth token in Settings -> Accounts.",
            PublishErrorCategory::RateLimited => "Wait before retrying or spread schedule slots further apart.",
            PublishErrorCategory::MediaInvalid => "Verify video codec, duration, aspect ratio, or file existence.",
            PublishErrorCategory::NetworkAmbiguous => "Check the platform first to confirm whether the post went live before retrying.",
            PublishErrorCategory::QuotaExceeded => "Daily platform API quota reached; reschedule to the next quota window.",
            PublishErrorCategory::PermissionDenied => "Check platform API permissions, privacy lock, or app audit status.",
            PublishErrorCategory::Unknown => "Inspect the attempt log details and retry when ready.",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobAttemptRecord {
    pub id: String,
    pub job_id: String,
    #[serde(default = "default_profile_id")]
    pub profile_id: String,
    pub attempt_no: u32,
    pub attempted_at: DateTime<Utc>,
    pub http_status: Option<u16>,
    pub error_category: Option<PublishErrorCategory>,
    pub message: String,
    /// `"ok"` | `"needs_review"` | `"failed"`
    pub outcome: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledJob {
    pub id: String,
    pub project_id: Option<String>,
    #[serde(default = "default_profile_id")]
    pub profile_id: String,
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
    #[serde(default)]
    pub error_category: Option<PublishErrorCategory>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
    pub attempts: u32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreflightStatus {
    Ready,
    NeedsAttention,
    Blocked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightCheckItem {
    pub id: String,
    pub status: PreflightStatus,
    pub title: String,
    pub detail: String,
    #[serde(default)]
    pub action: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightReport {
    pub platform: Platform,
    pub overall_status: PreflightStatus,
    pub checks: Vec<PreflightCheckItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoQcSpan {
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoQcReport {
    pub video_path: String,
    pub status: PreflightStatus,
    pub mean_volume_db: Option<f64>,
    pub max_volume_db: Option<f64>,
    pub clipping_risk: bool,
    pub too_quiet: bool,
    pub black_segments: Vec<AutoQcSpan>,
    pub freeze_segments: Vec<AutoQcSpan>,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FfmpegDownloadProgress {
    pub stage: String,
    pub percent: u8,
    pub downloaded_mb: f64,
    pub total_mb: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageCategoryStat {
    pub id: String,
    pub label: String,
    pub path: String,
    pub bytes: u64,
    pub file_count: usize,
    pub clearable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageBreakdown {
    pub total_bytes: u64,
    pub categories: Vec<StorageCategoryStat>,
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
    /// Only populated for platforms backed by own synced channel data or realtime Instagram `online_followers`.
    #[serde(default)]
    pub platform_heatmaps: HashMap<String, Vec<Vec<f64>>>,
    /// Verifiable source description for each populated own-account platform heatmap (and `"all"`).
    #[serde(default)]
    pub platform_heatmap_sources: HashMap<String, String>,
    /// Published industry-research 7x24 local-timezone heatmaps (Buffer, Sprout Social & Hootsuite 2025-2026)
    /// keyed by `"all" | "youtube" | "instagram" | "tiktok" | "facebook" | "threads"`.
    #[serde(default)]
    pub industry_heatmaps: HashMap<String, Vec<Vec<f64>>>,
    /// Explicit source attribution for each industry-research heatmap key.
    #[serde(default)]
    pub industry_heatmap_sources: HashMap<String, String>,
    /// Top local-timezone publishing slots derived from published industry research (2025-2026).
    #[serde(default)]
    pub industry_best_slots: Vec<BestTimeSlot>,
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
    #[serde(default = "default_subtitle_font")]
    pub subtitle_font: String,
    #[serde(default = "default_subtitle_position")]
    pub subtitle_position: String,
    #[serde(default)]
    pub remove_silence: bool,
    #[serde(default)]
    pub voice_enhance: bool,
    #[serde(default)]
    pub show_progress_bar: bool,
    #[serde(default)]
    pub hook_banner_text: Option<String>,
    #[serde(default)]
    pub outro_cta_text: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VisionModelInfo {
    pub id: String,
    pub label: String,
    /// `"human_animal"` | `"anime_character"`
    pub category: String,
    /// `"all"` | `"light"` | `"medium"` | `"heavy"`
    pub tier: String,
    pub size_mb: u32,
    pub license: String,
    pub installed: bool,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VisionStatus {
    /// `"auto"` | `"human_animal"` | `"anime_character"`
    pub subject_mode: String,
    /// `"light"` | `"medium"` | `"heavy"`
    pub model_tier: String,
    pub ready_for_active: bool,
    pub models_dir: String,
    pub models: Vec<VisionModelInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VisionDownloadProgress {
    pub model_id: String,
    pub stage: String,
    pub percent: u8,
    pub downloaded_mb: f64,
    pub total_mb: f64,
}
