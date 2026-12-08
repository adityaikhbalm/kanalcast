use anyhow::Result;
use chrono::{DateTime, Utc};
use clap::{Parser, Subcommand};
use kanalcast_core::application::{CoreServices, LocalCorePorts};
use kanalcast_core::config::{db_path, AppConfig, SecretKey, SecretStore};
use kanalcast_core::db::Database;
use kanalcast_core::http::validate_https_redirect_uri;
use kanalcast_core::media::{validate_for_platform, MediaEngine};
use kanalcast_core::models::{
    ClipPreset, FacebookOptions, InstagramOptions, Platform, PlatformPayload, PreflightStatus,
    ThreadsOptions, TiktokOptions, VerticalCropMode, YoutubeOptions,
};
use kanalcast_core::platforms::meta::MetaClient;
use kanalcast_core::platforms::threads::{split_thread_posts, ThreadsClient};
use kanalcast_core::platforms::tiktok::TiktokClient;
use kanalcast_core::platforms::youtube::YoutubeClient;
use kanalcast_core::platforms::{
    clear_cli_oauth_state, constant_time_eq, extract_oauth_code, extract_oauth_state,
    generate_pkce, generate_pkce_hex, peek_cli_oauth_state, save_cli_oauth_state,
    wait_for_oauth_code,
};
use kanalcast_core::preflight::run_publishing_preflight;
use kanalcast_core::scheduler::{
    cancel_job, recover_stuck_publishing_jobs, resolve_needs_review_job, retry_job,
    run_due_queue_with_options, schedule_job, sync_all_analytics_with_options, ScheduleRequest,
};
use kanalcast_core::seo::{
    enhance_seo_with_llm, fetch_available_models, generate_seo_package, import_project,
    score_title, test_llm_connection, transcribe_video_to_srt,
};
use kanalcast_core::storage::R2Client;
use kanalcast_core::whisper::{download_offline_bundle, whisper_status};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser)]
#[command(
    name = "kanalcast",
    version,
    about = "KanalCast: Multi-platform video publisher, 9:16 FFmpeg clipper, SEO & algorithm analytics CLI"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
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

    /// Authenticate interactively via OAuth2 (youtube | meta | threads | tiktok)
    Auth {
        platform: String,
        /// Optional custom redirect URI (required HTTPS URL for TikTok and Threads)
        #[arg(long)]
        redirect_uri: Option<String>,
        /// Optional authorization code pasted manually (for TikTok / Threads HTTPS callback)
        #[arg(long)]
        code: Option<String>,
        /// Optional PKCE verifier when completing a manual code exchange
        #[arg(long)]
        verifier: Option<String>,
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
        action: String,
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
        /// Crop mode: crop | pad_blur | pad_solid
        #[arg(long, default_value = "pad_blur")]
        mode: String,
        /// Horizontal crop pan offset (-1.0 to 1.0) for `crop` mode
        #[arg(long, default_value_t = 0.0)]
        pan_x: f32,
        /// Optional .srt file to burn into safe-zone above Shorts/Reels/TikTok UI
        #[arg(long)]
        srt: Option<PathBuf>,
    },

    /// Schedule or immediately publish to YouTube, Instagram, TikTok, Facebook, or Threads
    Schedule {
        #[arg(long)]
        platform: String,
        /// Local video path (optional for Threads text-only posts)
        #[arg(long)]
        video: Option<PathBuf>,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        description: String,
        /// Comma-separated YouTube tags
        #[arg(long, default_value = "")]
        tags: String,
        /// RFC3339 timestamp (e.g. 2026-12-01T19:00:00+07:00). Defaults to publish immediately.
        #[arg(long)]
        at: Option<String>,
        #[arg(long)]
        thumbnail: Option<PathBuf>,
        #[arg(long)]
        srt: Option<PathBuf>,
        #[arg(long)]
        playlist_id: Option<String>,
        /// Publish a Threads post as text-only without video (zero Cloudflare R2 required)
        #[arg(long)]
        text_only: bool,
        /// Optional Threads topic tag (without leading #)
        #[arg(long)]
        topic_tag: Option<String>,
        /// Threads reply control: everyone | accounts_you_follow | mentioned_only
        #[arg(long, default_value = "everyone")]
        reply_control: String,
        /// Force R2 queue for GitHub Actions cron instead of native scheduling
        #[arg(long)]
        force_queue: bool,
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
        #[arg(long)]
        platform: String,
        #[arg(long)]
        video: Option<PathBuf>,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "")]
        tags: String,
        #[arg(long)]
        at: Option<String>,
        #[arg(long)]
        text_only: bool,
        #[arg(long)]
        force_queue: bool,
    },

    /// Sync and analyze performance metrics across all connected platforms
    Analytics {
        #[command(subcommand)]
        action: AnalyticsAction,
    },
}

#[derive(Subcommand)]
enum AnalyticsAction {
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
    },
    /// Generate Algorithm Intelligence report & Best-Time WIB recommendations
    Report {
        /// Pull latest CI-synced snapshot from Cloudflare R2 first
        #[arg(long)]
        pull_r2: bool,
        #[arg(long)]
        json: bool,
    },
}

#[tokio::main]
async fn main() {
    if let Err(err) = run_cli().await {
        let safe = kanalcast_core::http::sanitize_error_text(&format!("{err:#}"), 800);
        eprintln!("Error: {safe}");
        std::process::exit(1);
    }
}

async fn run_cli() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let mut cfg = AppConfig::load()?;

    match cli.command {
        Commands::Status => {
            let media = MediaEngine::from_config(&cfg);
            let ff = media
                .check_ffmpeg()
                .unwrap_or_else(|e| format!("NOT FOUND ({e})"));
            println!("KanalCast v{}", env!("CARGO_PKG_VERSION"));
            println!("Timezone : {}", cfg.timezone);
            println!("FFmpeg   : {ff}");
            println!("\nConnected Services:");
            for st in SecretStore::status_report(&cfg) {
                let badge = if st.configured && st.has_token {
                    "READY"
                } else if st.configured {
                    "NEEDS AUTH"
                } else {
                    "UNCONFIGURED"
                };
                println!(
                    "  [{badge:<12}] {:<14} | {} | {}",
                    st.platform, st.mode, st.details
                );
            }
        }

        Commands::SetSecret { key, value, stdin } => {
            let sk = SecretKey::from_name(&key).ok_or_else(|| {
                anyhow::anyhow!(
                    "Unknown secret key '{key}'. See .env.example for valid secret key names."
                )
            })?;
            let secret_val = if stdin || value.is_none() {
                use std::io::Read;
                let mut buf = String::new();
                std::io::stdin().read_to_string(&mut buf)?;
                buf.trim().to_string()
            } else {
                eprintln!(
                    "Warning: passing secrets via CLI arguments can expose them in shell history. Prefer piping via `--stdin`."
                );
                value.unwrap_or_default()
            };
            SecretStore::set(sk, &secret_val)?;
            if secret_val.is_empty() {
                println!(
                    "Cleared secret '{}' from OS/user credential store.",
                    sk.env_name()
                );
            } else {
                println!(
                    "Saved secret '{}' securely in OS/user credential store.",
                    sk.env_name()
                );
            }
        }

        Commands::Auth {
            platform,
            redirect_uri,
            code,
            verifier,
        } => match platform.to_ascii_lowercase().as_str() {
            "youtube" | "yt" => {
                let yt = YoutubeClient::from_config(&cfg)?;
                let redir = redirect_uri
                    .unwrap_or_else(|| "http://127.0.0.1:8765/callback/youtube".to_string());
                let parsed_redir = url::Url::parse(&redir).map_err(|e| {
                    anyhow::anyhow!("Invalid YouTube --redirect-uri '{redir}': {e}")
                })?;
                let host = parsed_redir.host_str().unwrap_or("");
                if parsed_redir.scheme() != "http"
                    || (host != "127.0.0.1" && host != "localhost")
                    || parsed_redir.path() != "/callback/youtube"
                {
                    anyhow::bail!(
                        "YouTube local OAuth --redirect-uri must be http://127.0.0.1:<port>/callback/youtube or http://localhost:<port>/callback/youtube."
                    );
                }
                let port = parsed_redir.port().unwrap_or(8765);
                let (pkce_ver, challenge, state) = generate_pkce();
                let auth_url = yt.build_auth_url(&redir, &state, &challenge);
                println!("Open this URL in your browser to authorize YouTube:\n\n{auth_url}\n");
                println!("Waiting for OAuth callback on {redir} ...");
                let auth_code = wait_for_oauth_code(port, &state).await?;
                let meta = yt
                    .exchange_code_with_meta(&auth_code, &redir, &pkce_ver)
                    .await?;
                SecretStore::set(SecretKey::YoutubeRefreshToken, &meta.refresh_token)?;
                if let Some(sec) = meta.refresh_expires_in {
                    cfg.youtube_token_mode = "testing".into();
                    cfg.youtube_token_expires_at =
                        Some((Utc::now() + chrono::Duration::seconds(sec as i64)).to_rfc3339());
                    println!("YouTube authorized (Testing mode, 7-day refresh token stored securely).");
                } else {
                    cfg.youtube_token_mode = "production".into();
                    cfg.youtube_token_expires_at = None;
                    println!("YouTube authorized (Production mode, long-lived refresh token stored securely).");
                }
                cfg.save()?;
            }
            "meta" | "instagram" | "facebook" => {
                let meta = MetaClient::from_config(&cfg)?;
                let redir = redirect_uri
                    .or_else(|| {
                        let saved = cfg.oauth_https_redirect_uri.trim();
                        if saved.starts_with("https://") {
                            Some(saved.to_string())
                        } else {
                            None
                        }
                    })
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "Meta requires --redirect-uri https://<your-registered-domain>/callback (or configure oauth_https_redirect_uri in Settings)"
                        )
                    })?;
                validate_https_redirect_uri(&redir)?;
                let auth_code = match code {
                    Some(c) => {
                        let pend = peek_cli_oauth_state("meta").ok_or_else(|| {
                            anyhow::anyhow!(
                                "No active/unexpired Meta Step 1 OAuth session found. Run Step 1 first."
                            )
                        })?;
                        if pend.redirect_uri != redir {
                            anyhow::bail!(
                                "Redirect URI mismatch with Step 1 session. Run Step 1 again."
                            );
                        }
                        let got_state = extract_oauth_state(&c).ok_or_else(|| {
                            anyhow::anyhow!(
                                "Missing OAuth state parameter. Paste the full redirect URL (including ?code=...&state=...) from Step 1."
                            )
                        })?;
                        if !constant_time_eq(&got_state, &pend.state) {
                            anyhow::bail!(
                                "OAuth state mismatch (possible CSRF or stale login link). Run Step 1 again."
                            );
                        }
                        clear_cli_oauth_state();
                        extract_oauth_code(&c)
                    }
                    None => {
                        let (_ver, _ch, state) = generate_pkce();
                        save_cli_oauth_state("meta", &redir, &state, None)?;
                        let auth_url = meta.build_auth_url(&redir, &state);
                        println!(
                            "Step 1 - Open this URL in your browser to authorize Meta (Instagram + Facebook):\n\n{auth_url}\n"
                        );
                        println!(
                            "Step 2 - After redirect to {redir}, copy the FULL URL (including ?code=...&state=...) and run:\n  kanalcast auth meta --redirect-uri \"{redir}\" --code \"<PASTE_FULL_URL>\""
                        );
                        return Ok(());
                    }
                };
                let (long_token, expires_in) = meta
                    .exchange_code_for_long_lived_with_meta(&auth_code, &redir)
                    .await?;
                SecretStore::set(SecretKey::MetaAccessToken, &long_token)?;
                cfg.meta_token_expires_at = expires_in
                    .map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
                if cfg.meta_page_id.is_empty() || cfg.meta_ig_user_id.is_empty() {
                    let disc = meta.discover_page_and_ig_ids_detailed(&long_token).await;
                    if cfg.meta_page_id.is_empty() {
                        if let Some(id) = disc.page_id {
                            cfg.meta_page_id = id;
                        }
                    }
                    if cfg.meta_ig_user_id.is_empty() {
                        if let Some(id) = disc.ig_user_id {
                            cfg.meta_ig_user_id = id;
                        }
                    }
                    if let Some(diag) = disc.diagnostic {
                        eprintln!("Note: {diag}");
                    }
                }
                cfg.save()?;
                println!("Meta authorized! 60-day long-lived token stored securely.");
            }
            "threads" | "th" => {
                let th = ThreadsClient::from_config(&cfg)?;
                let redir = redirect_uri.ok_or_else(|| {
                    anyhow::anyhow!(
                        "Threads requires --redirect-uri https://<your-registered-domain>/callback"
                    )
                })?;
                validate_https_redirect_uri(&redir)?;
                if let Some(c) = code {
                    let pend = peek_cli_oauth_state("threads").ok_or_else(|| {
                        anyhow::anyhow!(
                            "No active/unexpired Threads Step 1 OAuth session found. Run Step 1 first."
                        )
                    })?;
                    if pend.redirect_uri != redir {
                        anyhow::bail!(
                            "Redirect URI mismatch with Step 1 session. Run Step 1 again."
                        );
                    }
                    let got_state = extract_oauth_state(&c).ok_or_else(|| {
                        anyhow::anyhow!(
                            "Missing OAuth state parameter. Paste the full redirect URL (including ?code=...&state=...) from Step 1."
                        )
                    })?;
                    if !constant_time_eq(&got_state, &pend.state) {
                        anyhow::bail!(
                            "OAuth state mismatch (possible CSRF or stale login link). Run Step 1 again."
                        );
                    }
                    clear_cli_oauth_state();
                    let clean_code = extract_oauth_code(&c);
                    let (long_token, user_id, expires_in) = th
                        .exchange_code_for_long_lived_with_meta(&clean_code, &redir)
                        .await?;
                    SecretStore::set(SecretKey::ThreadsAccessToken, &long_token)?;
                    if !user_id.is_empty() {
                        cfg.threads_user_id = user_id;
                    }
                    cfg.threads_token_expires_at = expires_in
                        .map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
                    cfg.save()?;
                    println!("Threads authorized! 60-day long-lived token stored securely.");
                } else {
                    let (_ver, _ch, state) = generate_pkce();
                    save_cli_oauth_state("threads", &redir, &state, None)?;
                    let auth_url = th.build_auth_url(&redir, &state);
                    println!("1) Open this URL in your browser:\n\n{auth_url}\n");
                    println!(
                        "2) After redirect, copy the FULL redirect URL (including ?code=...&state=...) and run:\n   \
                        kanalcast auth threads --redirect-uri {redir} --code \"<FULL_URL>\""
                    );
                }
            }
            "refresh" | "refresh-threads" => {
                let th = ThreadsClient::from_config(&cfg)?;
                let (refreshed, expires_in) = th.refresh_long_lived_token().await?;
                SecretStore::set(SecretKey::ThreadsAccessToken, &refreshed)?;
                cfg.threads_token_expires_at = expires_in
                    .map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
                cfg.save()?;
                println!("Threads token refreshed for another 60 days.");
            }
            "tiktok" | "tt" => {
                let tt = TiktokClient::from_env_or_store()?;
                let redir = redirect_uri.ok_or_else(|| {
                    anyhow::anyhow!(
                        "TikTok requires --redirect-uri https://<your-registered-domain>/callback"
                    )
                })?;
                validate_https_redirect_uri(&redir)?;
                if let Some(c) = code {
                    let pend = peek_cli_oauth_state("tiktok").ok_or_else(|| {
                        anyhow::anyhow!(
                            "No active/unexpired TikTok Step 1 OAuth session found. Run Step 1 first."
                        )
                    })?;
                    if pend.redirect_uri != redir {
                        anyhow::bail!(
                            "Redirect URI mismatch with Step 1 session. Run Step 1 again."
                        );
                    }
                    let got_state = extract_oauth_state(&c).ok_or_else(|| {
                        anyhow::anyhow!(
                            "Missing OAuth state parameter. Paste the full redirect URL (including ?code=...&state=...) from Step 1."
                        )
                    })?;
                    if !constant_time_eq(&got_state, &pend.state) {
                        anyhow::bail!(
                            "OAuth state mismatch (possible CSRF or stale login link). Run Step 1 again."
                        );
                    }
                    let effective_verifier = pend
                        .verifier
                        .or(verifier)
                        .ok_or_else(|| {
                            anyhow::anyhow!(
                                "Missing saved PKCE verifier (expired or Step 1 not run). Run Step 1 again first."
                            )
                        })?;
                    clear_cli_oauth_state();
                    let clean_code = extract_oauth_code(&c);
                    let meta = tt
                        .exchange_code_with_meta(&clean_code, &redir, &effective_verifier)
                        .await?;
                    if meta.refresh_token.trim().is_empty() {
                        anyhow::bail!(
                            "TikTok did not return a refresh_token. Revoke prior app authorization and retry."
                        );
                    }
                    SecretStore::set(SecretKey::TiktokRefreshToken, &meta.refresh_token)?;
                    if !meta.open_id.is_empty() {
                        cfg.tiktok_open_id = meta.open_id;
                    }
                    cfg.tiktok_token_expires_at = meta
                        .refresh_expires_in
                        .map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
                    cfg.save()?;
                    println!("TikTok authorized! Refresh token stored securely.");
                } else {
                    let (pkce_ver, challenge, state) = generate_pkce_hex();
                    save_cli_oauth_state("tiktok", &redir, &state, Some(pkce_ver))?;
                    let auth_url = tt.build_auth_url(&redir, &state, &challenge);
                    println!("1) Open this URL in your browser:\n\n{auth_url}\n");
                    println!(
                        "2) After redirect, copy the FULL redirect URL (including ?code=...&state=...) and run:\n   \
                        kanalcast auth tiktok --redirect-uri {redir} --code \"<FULL_URL>\""
                    );
                }
            }
            other => anyhow::bail!(
                "Unsupported auth provider '{other}'. Use youtube, meta, threads, refresh-threads, or tiktok."
            ),
        },

        Commands::Import { path, json } => {
            let db = Arc::new(Database::open(&db_path()?)?);
            let services = CoreServices::new(LocalCorePorts::new(db));
            let project = services.import_and_save_project(&path)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&project)?);
            } else {
                println!("Imported project: {}", project.name);
                if let Some(ref p) = project.probe {
                    println!(
                        "Video    : {} ({}x{}, {:.1}s, {}, {:.1} MB)",
                        p.path,
                        p.width,
                        p.height,
                        p.duration_sec,
                        p.video_codec,
                        p.size_bytes as f64 / (1024.0 * 1024.0)
                    );
                }
                println!("Chapters : {}", project.chapters.len());
                for c in &project.chapters {
                    println!(
                        "  {:>2}. {:>5.1}s - {:>5.1}s  {}",
                        c.index, c.start_sec, c.end_sec, c.title
                    );
                }
                println!("Suggested 9:16 Clips: {}", project.recommended_clips.len());
                for clip in &project.recommended_clips {
                    println!(
                        "  - {} ({:.1}s -> {:.1}s): {}",
                        clip.label, clip.start_sec, clip.end_sec, clip.reason
                    );
                }
            }
        }

        Commands::Seo {
            path,
            write_srt,
            ai,
            json,
        } => {
            let project = import_project(&path, &cfg)?;
            let mut pkg = generate_seo_package(&project, &cfg);
            if ai {
                pkg = enhance_seo_with_llm(&project, &pkg, &cfg).await?;
            }
            if let Some(srt_path) = write_srt {
                kanalcast_core::config::atomic_write_file(
                    &srt_path,
                    pkg.srt_subtitles.as_bytes(),
                    false,
                )?;
                eprintln!("Wrote SRT subtitles to {}", srt_path.display());
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&pkg)?);
            } else {
                println!("Primary Title: {}", pkg.primary_title);
                println!("\nTitle Variants:");
                for v in &pkg.title_variants {
                    println!("  [{:>3}/100 | {:>2} chars] {}", v.score, v.char_count, v.title);
                }
                println!("\nYouTube Description:\n{}\n", pkg.youtube_description);
                println!(
                    "YouTube Tags ({}/500 chars):\n  {}",
                    pkg.youtube_tags_char_count,
                    pkg.youtube_tags.join(", ")
                );
                println!("\nInstagram Caption:\n{}", pkg.instagram_caption);
                println!("\nTikTok Caption:\n{}", pkg.tiktok_caption);
                println!("\nThreads Post:\n{}", pkg.threads_post);
            }
        }

        Commands::LintTitle { title } => {
            let scored = score_title(&title);
            println!("{}", serde_json::to_string_pretty(&scored)?);
        }

        Commands::TestAi => {
            let summary = test_llm_connection(&cfg).await?;
            println!("{summary}");
        }

        Commands::Models => {
            let api_key = SecretStore::llm_api_key_for_provider(&cfg, &cfg.llm_provider);
            let base = if cfg.llm_provider.eq_ignore_ascii_case("openai_compatible") {
                Some(cfg.llm_base_url.as_str())
            } else {
                None
            };
            let models =
                fetch_available_models(&cfg.llm_provider, base, api_key.as_deref()).await?;
            for m in models {
                println!("{m}");
            }
        }

        Commands::Whisper { action, model } => {
            if action.eq_ignore_ascii_case("download") {
                let mut next_cfg = cfg.clone();
                next_cfg.whisper_mode = "offline".into();
                next_cfg.whisper_offline_model = model.clone();
                next_cfg.save()?;
                let mut last_pct = 255u8;
                let st = download_offline_bundle(&next_cfg, &model, |p| {
                    if p.percent != last_pct && (p.percent % 10 == 0 || p.percent == 100) {
                        last_pct = p.percent;
                        eprintln!(
                            "[whisper] {}: {}% ({:.1}/{:.1} MB)",
                            p.stage, p.percent, p.downloaded_mb, p.total_mb
                        );
                    }
                })
                .await?;
                println!("{}", serde_json::to_string_pretty(&st)?);
            } else {
                let st = whisper_status(&cfg);
                println!("{}", serde_json::to_string_pretty(&st)?);
            }
        }

        Commands::Transcribe { video, output } => {
            let srt = transcribe_video_to_srt(&video, &cfg).await?;
            if let Some(out_path) = output {
                kanalcast_core::config::atomic_write_file(&out_path, srt.as_bytes(), false)?;
                println!("Wrote Whisper SRT to {}", out_path.display());
            } else {
                println!("{srt}");
            }
        }

        Commands::Clip {
            input,
            output,
            start,
            end,
            mode,
            pan_x,
            srt,
        } => {
            let crop_mode = match mode.to_ascii_lowercase().as_str() {
                "crop" => VerticalCropMode::Crop,
                "pad_solid" => VerticalCropMode::PadSolid,
                "split_top_face" => VerticalCropMode::SplitTopFace,
                "split_top_screen" => VerticalCropMode::SplitTopScreen,
                _ => VerticalCropMode::PadBlur,
            };
            let preset = ClipPreset {
                id: "cli-clip".into(),
                label: "CLI Vertical Clip".into(),
                start_sec: start,
                end_sec: end,
                crop_mode,
                crop_x_offset: pan_x,
                burn_subtitles: srt.is_some(),
                reason: "CLI export".into(),
                ..ClipPreset::default()
            };
            let media = MediaEngine::from_config(&cfg);
            let res = media.render_vertical_clip(&input, &output, &preset, srt.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }

        Commands::Schedule {
            platform,
            video,
            title,
            description,
            tags,
            at,
            thumbnail,
            srt,
            playlist_id,
            text_only,
            topic_tag,
            reply_control,
            force_queue,
        } => {
            let plat: Platform = platform.parse().map_err(|e: String| anyhow::anyhow!(e))?;
            let media = MediaEngine::from_config(&cfg);
            let attach_threads_video = matches!(plat, Platform::Threads) && !text_only && video.is_some();
            let needs_video = !matches!(plat, Platform::Threads) || attach_threads_video;

            let probe = if needs_video {
                let video_path = video.as_ref().ok_or_else(|| {
                    anyhow::anyhow!(
                        "--video <PATH> is required for {} (omit only for `--platform threads --text-only`).",
                        plat.display_name()
                    )
                })?;
                let p = media.probe(video_path)?;
                let warnings = validate_for_platform(&p, plat);
                for w in &warnings {
                    eprintln!("[WARN] {w}");
                }
                Some(p)
            } else {
                None
            };

            let scheduled_for = match at {
                Some(ref raw) => DateTime::parse_from_rfc3339(raw)?.with_timezone(&Utc),
                None => Utc::now(),
            };

            let tag_list: Vec<String> = tags
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();

            let payload = match plat {
                Platform::Youtube => PlatformPayload::Youtube(YoutubeOptions {
                    title,
                    description,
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
                    thumbnail_path: thumbnail.map(|p| p.to_string_lossy().into_owned()),
                    caption_srt_path: srt.map(|p| p.to_string_lossy().into_owned()),
                    playlist_id,
                    publish_at: None,
                    is_short: probe
                        .as_ref()
                        .map(|p| p.height >= p.width && p.duration_sec <= 180.0)
                        .unwrap_or(false),
                    related_video_id: None,
                    first_comment: None,
                }),
                Platform::Instagram => PlatformPayload::Instagram(InstagramOptions {
                    caption: if description.is_empty() {
                        title
                    } else {
                        description
                    },
                    share_to_feed: true,
                    cover_url: None,
                    thumb_offset_ms: Some(1500),
                    is_trial_reel: false,
                    is_ai_generated: false,
                    first_comment: None,
                }),
                Platform::Tiktok => PlatformPayload::Tiktok(TiktokOptions {
                    caption: if description.is_empty() {
                        title
                    } else {
                        description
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
                        .as_ref()
                        .map(|p| p.is_vertical() && p.duration_sec <= 90.0)
                        .unwrap_or(false);
                    PlatformPayload::Facebook(FacebookOptions {
                        title,
                        description,
                        as_reel,
                        scheduled_publish_time: None,
                        first_comment: None,
                    })
                }
                Platform::Threads => {
                    let raw = if description.is_empty() {
                        title
                    } else {
                        description
                    };
                    let (root, extra_posts) = split_thread_posts(&raw);
                    PlatformPayload::Threads(ThreadsOptions {
                        text: root,
                        attach_video: attach_threads_video,
                        topic_tag,
                        reply_control,
                        extra_posts,
                        is_made_with_ai: false,
                    })
                }
            };

            let local_video_path = if needs_video {
                video
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
            } else {
                String::new()
            };

            let db = Database::open(&db_path()?)?;
            let job = schedule_job(
                &db,
                &cfg,
                ScheduleRequest {
                    project_id: None,
                    local_video_path,
                    scheduled_for,
                    payload,
                    force_queue,
                },
            )
            .await?;

            println!("{}", serde_json::to_string_pretty(&job)?);
        }

        Commands::RunQueue {
            remote,
            require_encryption,
        } => {
            let db = if remote {
                None
            } else {
                let opened = Database::open(&db_path()?)?;
                let recovered = recover_stuck_publishing_jobs(&opened);
                if recovered > 0 {
                    eprintln!(
                        "[WARN] Moved {recovered} interrupted Publishing job(s) to NeedsReview."
                    );
                }
                Some(opened)
            };
            let summary =
                run_due_queue_with_options(db.as_ref(), &cfg, remote, require_encryption).await?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
            if summary.failed > 0 {
                std::process::exit(1);
            }
        }

        Commands::Queue { remote } => {
            let jobs = if remote {
                R2Client::from_config(&cfg)?.pull_queue().await?
            } else {
                let db = Database::open(&db_path()?)?;
                db.list_jobs(None)?
            };
            for j in &jobs {
                let short_id: String = j.id.chars().take(8).collect();
                println!(
                    "{} | {:<10} | {:<16} | {} | {}",
                    short_id,
                    j.platform.as_str(),
                    j.status.as_str(),
                    j.scheduled_for.to_rfc3339(),
                    j.release_url
                        .as_deref()
                        .or(j.error_message.as_deref())
                        .unwrap_or("-")
                );
            }
            if jobs.is_empty() {
                println!("Queue is empty.");
            }
        }

        Commands::Retry { job_id } => {
            let db = Database::open(&db_path()?)?;
            let job = retry_job(&db, &cfg, &job_id).await?;
            println!("{}", serde_json::to_string_pretty(&job)?);
        }

        Commands::Cancel { job_id } => {
            let db = Database::open(&db_path()?)?;
            let job = cancel_job(&db, &cfg, &job_id).await?;
            println!("{}", serde_json::to_string_pretty(&job)?);
        }

        Commands::ResolveReview {
            job_id,
            mark_published,
            release_url,
        } => {
            let db = Database::open(&db_path()?)?;
            let job =
                resolve_needs_review_job(&db, &cfg, &job_id, mark_published, release_url).await?;
            println!("{}", serde_json::to_string_pretty(&job)?);
        }

        Commands::Preflight {
            platform,
            video,
            title,
            description,
            tags,
            at,
            text_only,
            force_queue,
        } => {
            let plat: Platform = platform.parse().map_err(|e: String| anyhow::anyhow!(e))?;
            let media = MediaEngine::from_config(&cfg);
            let attach_threads_video =
                matches!(plat, Platform::Threads) && !text_only && video.is_some();
            let probe = video.as_ref().and_then(|vp| media.probe(vp).ok());
            let scheduled_for = match at {
                Some(ref raw) => DateTime::parse_from_rfc3339(raw)?.with_timezone(&Utc),
                None => Utc::now(),
            };
            let tag_list: Vec<String> = tags
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let payload = match plat {
                Platform::Youtube => PlatformPayload::Youtube(YoutubeOptions {
                    title,
                    description,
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
                    thumbnail_path: None,
                    caption_srt_path: None,
                    playlist_id: None,
                    publish_at: None,
                    is_short: probe
                        .as_ref()
                        .map(|p| p.height >= p.width && p.duration_sec <= 180.0)
                        .unwrap_or(false),
                    related_video_id: None,
                    first_comment: None,
                }),
                Platform::Instagram => PlatformPayload::Instagram(InstagramOptions {
                    caption: if description.is_empty() { title } else { description },
                    share_to_feed: true,
                    cover_url: None,
                    thumb_offset_ms: Some(1500),
                    is_trial_reel: false,
                    is_ai_generated: false,
                    first_comment: None,
                }),
                Platform::Tiktok => PlatformPayload::Tiktok(TiktokOptions {
                    caption: if description.is_empty() { title } else { description },
                    post_mode: cfg.tiktok_post_mode.clone(),
                    privacy_level: "PUBLIC_TO_EVERYONE".into(),
                    disable_duet: false,
                    disable_comment: false,
                    disable_stitch: false,
                    is_aigc: false,
                    cover_timestamp_ms: Some(1500),
                }),
                Platform::Facebook => PlatformPayload::Facebook(FacebookOptions {
                    title,
                    description,
                    as_reel: probe
                        .as_ref()
                        .map(|p| p.is_vertical() && p.duration_sec <= 90.0)
                        .unwrap_or(false),
                    scheduled_publish_time: None,
                    first_comment: None,
                }),
                Platform::Threads => {
                    let raw = if description.is_empty() { title } else { description };
                    let (root, extra_posts) = split_thread_posts(&raw);
                    PlatformPayload::Threads(ThreadsOptions {
                        text: root,
                        attach_video: attach_threads_video,
                        topic_tag: None,
                        reply_control: "everyone".into(),
                        extra_posts,
                        is_made_with_ai: false,
                    })
                }
            };
            let db = Database::open(&db_path()?)?;
            let req = ScheduleRequest {
                project_id: None,
                local_video_path: video
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                scheduled_for,
                payload,
                force_queue,
            };
            let report = run_publishing_preflight(&req, &cfg, &db, None, probe.as_ref());
            println!("{}", serde_json::to_string_pretty(&report)?);
            if report.overall_status == PreflightStatus::Blocked {
                std::process::exit(1);
            }
        }

        Commands::Analytics { action } => match action {
            AnalyticsAction::Sync {
                push_r2,
                ci,
                require_encryption,
            } => {
                let db = if ci {
                    None
                } else {
                    Some(Database::open(&db_path()?)?)
                };
                let summary =
                    sync_all_analytics_with_options(db.as_ref(), &cfg, push_r2, require_encryption)
                        .await?;
                println!("{}", serde_json::to_string_pretty(&summary)?);
                let any_succeeded = summary.per_platform.iter().any(|(_, _, err)| err.is_none());
                let configured_errors = summary
                    .per_platform
                    .iter()
                    .filter(|(_, _, err)| {
                        err.as_deref()
                            .map(|e| !e.contains("not configured") && !e.contains("Missing"))
                            .unwrap_or(false)
                    })
                    .count();
                if !any_succeeded && configured_errors > 0 {
                    std::process::exit(1);
                }
            }
            AnalyticsAction::Report { pull_r2, json } => {
                let db = Arc::new(Database::open(&db_path()?)?);
                if pull_r2 {
                    let r2 = R2Client::from_config(&cfg)?;
                    let pulled = r2.pull_analytics().await?;
                    db.upsert_metrics_batch(&pulled)?;
                }
                let services = CoreServices::new(LocalCorePorts::new(db));
                let report = services.build_algorithm_report()?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!(
                        "KanalCast Algorithm Intelligence ({} | mode: {})",
                        report.timezone, report.data_mode
                    );
                    println!("Overall Health Score: {}/100\n", report.overall_health_score);
                    println!("Best Publish Slots ({}):", report.timezone);
                    for s in &report.best_slots {
                        println!(
                            "  {:<10} | {:<6} {:02}:00 | score {:>5.1} ({})",
                            s.platform.as_str(),
                            s.weekday_label,
                            s.hour_local,
                            s.score,
                            s.source
                        );
                    }
                    println!("\nDiagnostics:");
                    for d in &report.diagnostics {
                        println!("  [{}] {}: {}\n        -> {}", d.severity.to_uppercase(), d.metric, d.summary, d.action);
                    }
                }
            }
        },
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_queue_management_and_preflight_subcommands() {
        let cli = Cli::try_parse_from([
            "kanalcast",
            "run-queue",
            "--remote",
            "--require-encryption",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Commands::RunQueue {
                remote: true,
                require_encryption: true
            }
        ));

        let pre = Cli::try_parse_from([
            "kanalcast",
            "preflight",
            "--platform",
            "threads",
            "--title",
            "Hello",
            "--text-only",
        ])
        .unwrap();
        assert!(matches!(
            pre.command,
            Commands::Preflight {
                text_only: true,
                ..
            }
        ));

        let retry = Cli::try_parse_from(["kanalcast", "retry", "job-123"]).unwrap();
        assert!(matches!(retry.command, Commands::Retry { job_id } if job_id == "job-123"));

        let cancel = Cli::try_parse_from(["kanalcast", "cancel", "job-123"]).unwrap();
        assert!(matches!(cancel.command, Commands::Cancel { job_id } if job_id == "job-123"));

        let resolve = Cli::try_parse_from([
            "kanalcast",
            "resolve-review",
            "job-123",
            "--mark-published",
            "--release-url",
            "https://youtu.be/abc",
        ])
        .unwrap();
        assert!(matches!(
            resolve.command,
            Commands::ResolveReview {
                mark_published: true,
                ..
            }
        ));
    }
}
