use clap::{Args, Parser, Subcommand, ValueEnum};
use kanalcast_core::models::VerticalCropMode;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "kanalcast",
    version,
    about = "KanalCast: Multi-platform video publisher, 9:16 FFmpeg clipper, SEO & algorithm analytics CLI"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhisperAction {
    Status,
    Download,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliCropMode {
    #[value(name = "crop")]
    Crop,
    #[value(name = "pad_blur")]
    PadBlur,
    #[value(name = "pad_solid")]
    PadSolid,
    #[value(name = "split_top_face")]
    SplitTopFace,
    #[value(name = "split_top_screen")]
    SplitTopScreen,
}

impl From<CliCropMode> for VerticalCropMode {
    fn from(value: CliCropMode) -> Self {
        match value {
            CliCropMode::Crop => VerticalCropMode::Crop,
            CliCropMode::PadBlur => VerticalCropMode::PadBlur,
            CliCropMode::PadSolid => VerticalCropMode::PadSolid,
            CliCropMode::SplitTopFace => VerticalCropMode::SplitTopFace,
            CliCropMode::SplitTopScreen => VerticalCropMode::SplitTopScreen,
        }
    }
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliReplyControl {
    #[value(name = "everyone")]
    Everyone,
    #[value(name = "accounts_you_follow")]
    AccountsYouFollow,
    #[value(name = "mentioned_only")]
    MentionedOnly,
}

impl CliReplyControl {
    pub fn as_str(self) -> &'static str {
        match self {
            CliReplyControl::Everyone => "everyone",
            CliReplyControl::AccountsYouFollow => "accounts_you_follow",
            CliReplyControl::MentionedOnly => "mentioned_only",
        }
    }
}

/// Shared publishing arguments used by both `schedule` and `preflight` so preflight
/// checks always validate the exact same payload options that `schedule` dispatches.
#[derive(Args, Debug, Clone)]
pub struct PublishArgs {
    #[arg(long)]
    pub platform: String,
    /// Local video path (optional for Threads text-only posts)
    #[arg(long)]
    pub video: Option<PathBuf>,
    #[arg(long)]
    pub title: String,
    #[arg(long, default_value = "")]
    pub description: String,
    /// Comma-separated YouTube tags
    #[arg(long, default_value = "")]
    pub tags: String,
    /// RFC3339 timestamp (e.g. 2026-12-01T19:00:00+07:00). Defaults to publish immediately.
    #[arg(long)]
    pub at: Option<String>,
    #[arg(long)]
    pub thumbnail: Option<PathBuf>,
    #[arg(long)]
    pub srt: Option<PathBuf>,
    #[arg(long)]
    pub playlist_id: Option<String>,
    /// Publish a Threads post as text-only without video (zero Cloudflare R2 required)
    #[arg(long)]
    pub text_only: bool,
    /// Optional Threads topic tag (without leading #)
    #[arg(long)]
    pub topic_tag: Option<String>,
    /// Threads reply control
    #[arg(long, value_enum, default_value_t = CliReplyControl::Everyone)]
    pub reply_control: CliReplyControl,
    /// Force R2 queue for GitHub Actions cron instead of native scheduling
    #[arg(long)]
    pub force_queue: bool,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Inspect local config, FFmpeg health, and connected platform credential status
    Status,

    /// Set a secret in OS Credential Manager / secure local vault (never written to git).
    /// Omit `value` (or pass `--stdin`) to read the secret securely from stdin without shell history exposure.
    SetSecret {
        /// Secret env name (e.g. YOUTUBE_CLIENT_ID, R2_ACCESS_KEY_ID, LLM_API_KEY)
        key: String,
        /// Optional secret value (prefer stdin to avoid shell history / argv exposure)
        value: Option<String>,
        /// Read secret value from standard input
        #[arg(long)]
        stdin: bool,
    },

    /// Authenticate interactively via OAuth2 (youtube | meta | threads | refresh-threads | tiktok)
    Auth {
        platform: String,
        /// Optional custom redirect URI (required HTTPS URL for Meta, TikTok, and Threads; falls back to saved oauth_https_redirect_uri)
        #[arg(long)]
        redirect_uri: Option<String>,
        /// Optional authorization code or full callback URL pasted manually (prefer --code-stdin to avoid shell history)
        #[arg(long)]
        code: Option<String>,
        /// Read the full callback URL or authorization code securely from stdin
        #[arg(long)]
        code_stdin: bool,
    },

    /// Import a video file or structured episode folder (parses parts_manifest.json + narration)
    Import {
        path: PathBuf,
        #[arg(long)]
        json: bool,
    },

    /// Generate SEO titles, YouTube chapters, tags (<=500 chars), captions & .srt subtitles
    Seo {
        path: PathBuf,
        /// Optional output path to write generated .srt subtitle file
        #[arg(long)]
        write_srt: Option<PathBuf>,
        /// Enhance copy using configured LLM_API_KEY (Gemini / OpenAI / Anthropic)
        #[arg(long)]
        ai: bool,
        #[arg(long)]
        json: bool,
    },

    /// Lint and score a YouTube title for CTR readability and length
    LintTitle { title: String },

    /// Verify configured AI provider, model, base URL, and key
    TestAi,

    /// List available AI models from the configured provider's /models endpoint
    Models,

    /// Inspect or download offline whisper.cpp runtime and models (base | small-q5_1 | large-v3-turbo-q5_0)
    Whisper {
        /// Action: status | download
        #[arg(value_enum)]
        action: WhisperAction,
        /// Offline model id when action=download (default: large-v3-turbo-q5_0)
        #[arg(long, default_value = "large-v3-turbo-q5_0")]
        model: String,
    },

    /// Transcribe a video's audio track to timed .srt subtitles via Whisper (offline or online)
    Transcribe {
        video: PathBuf,
        #[arg(long)]
        output: Option<PathBuf>,
    },

    /// Render a 1080x1920 9:16 vertical clip using FFmpeg with BT.709 + -14 LUFS loudnorm
    Clip {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long)]
        end: f64,
        /// Vertical framing mode
        #[arg(long, value_enum, default_value_t = CliCropMode::PadBlur)]
        mode: CliCropMode,
        /// Horizontal crop pan offset (-1.0 to 1.0) for `crop` mode
        #[arg(long, default_value_t = 0.0)]
        pan_x: f32,
        /// Optional .srt file to burn into safe-zone above Shorts/Reels/TikTok UI
        #[arg(long)]
        srt: Option<PathBuf>,
    },

    /// Schedule or immediately publish to YouTube, Instagram, TikTok, Facebook, or Threads
    Schedule {
        #[command(flatten)]
        args: PublishArgs,
    },

    /// Execute due scheduled jobs (used locally or by GitHub Actions cron every 30 min)
    RunQueue {
        /// Pull and update queue from encrypted Cloudflare R2 private blob (CI mode)
        #[arg(long)]
        remote: bool,
        /// Fail closed if KANALCAST_QUEUE_KEY encryption is not configured
        #[arg(long)]
        require_encryption: bool,
    },

    /// List scheduled jobs in local SQLite or remote R2 queue
    Queue {
        #[arg(long)]
        remote: bool,
        /// Fail closed if KANALCAST_QUEUE_KEY encryption is not configured (applies to --remote)
        #[arg(long)]
        require_encryption: bool,
    },

    /// Retry a failed, draft, cancelled, or queued job immediately
    Retry { job_id: String },

    /// Cancel a queued or failed job (and clean up staged R2 media)
    Cancel { job_id: String },

    /// Resolve a NeedsReview job as either already published or failed/retryable
    ResolveReview {
        job_id: String,
        /// Mark as confirmed live on platform instead of unlocking for retry
        #[arg(long)]
        mark_published: bool,
        /// Optional release URL when marking as published
        #[arg(long)]
        release_url: Option<String>,
    },

    /// Run Smart Preflight checks on a draft publish request without uploading
    Preflight {
        #[command(flatten)]
        args: PublishArgs,
    },

    /// Sync and analyze performance metrics across all connected platforms
    Analytics {
        #[command(subcommand)]
        action: AnalyticsAction,
    },
}

#[derive(Subcommand, Debug)]
pub enum AnalyticsAction {
    /// Pull fresh metrics from YouTube Analytics v2, Instagram Insights, Facebook, and TikTok
    Sync {
        /// Mirror encrypted analytics snapshot to Cloudflare R2 (for GitHub Actions daily cron)
        #[arg(long)]
        push_r2: bool,
        /// Skip local SQLite writes (headless CI runner mode)
        #[arg(long)]
        ci: bool,
        /// Fail closed if KANALCAST_QUEUE_KEY encryption is not configured
        #[arg(long)]
        require_encryption: bool,
        /// Exit 0 if at least one platform succeeded even when another configured platform failed
        #[arg(long)]
        allow_partial: bool,
    },
    /// Generate Algorithm Intelligence report & Best-Time WIB recommendations
    Report {
        /// Pull latest CI-synced snapshot from Cloudflare R2 first
        #[arg(long)]
        pull_r2: bool,
        /// Fail closed if KANALCAST_QUEUE_KEY encryption is not configured (applies to --pull-r2)
        #[arg(long)]
        require_encryption: bool,
        #[arg(long)]
        json: bool,
    },
}
