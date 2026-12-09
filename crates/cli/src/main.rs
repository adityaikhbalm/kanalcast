mod args;
mod commands;
mod io_safety;
mod payload;

use anyhow::Result;
use args::{Cli, Commands};
use clap::Parser;
use kanalcast_core::config::AppConfig;
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    match run_cli().await {
        Ok(code) => code,
        Err(err) => {
            let safe = kanalcast_core::http::sanitize_error_text(&format!("{err:#}"), 800);
            eprintln!("Error: {safe}");
            ExitCode::FAILURE
        }
    }
}

async fn run_cli() -> Result<ExitCode> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let cfg = tokio::task::spawn_blocking(AppConfig::load).await??;

    match cli.command {
        Commands::Status => commands::system::cmd_status(&cfg).await,
        Commands::SetSecret { key, value, stdin } => {
            commands::system::cmd_set_secret(key, value, stdin).await
        }
        Commands::Auth {
            platform,
            redirect_uri,
            code,
            code_stdin,
        } => commands::auth::cmd_auth(&cfg, platform, redirect_uri, code, code_stdin).await,
        Commands::Import { path, json } => commands::media::cmd_import(path, json).await,
        Commands::Seo {
            path,
            write_srt,
            ai,
            json,
        } => commands::media::cmd_seo(&cfg, path, write_srt, ai, json).await,
        Commands::LintTitle { title } => commands::media::cmd_lint_title(&cfg, title),
        Commands::TestAi => commands::system::cmd_test_ai(&cfg).await,
        Commands::Models => commands::system::cmd_models(&cfg).await,
        Commands::Whisper { action, model } => {
            commands::system::cmd_whisper(&cfg, action, model).await
        }
        Commands::Transcribe { video, output } => {
            commands::media::cmd_transcribe(&cfg, video, output).await
        }
        Commands::Clip {
            input,
            output,
            start,
            end,
            mode,
            pan_x,
            srt,
        } => commands::media::cmd_clip(&cfg, input, output, start, end, mode, pan_x, srt).await,
        Commands::Schedule { args } => commands::queue::cmd_schedule(&cfg, args).await,
        Commands::RunQueue {
            remote,
            require_encryption,
        } => commands::queue::cmd_run_queue(&cfg, remote, require_encryption).await,
        Commands::Queue {
            remote,
            require_encryption,
        } => commands::queue::cmd_queue(&cfg, remote, require_encryption).await,
        Commands::Retry { job_id } => commands::queue::cmd_retry(&cfg, job_id).await,
        Commands::Cancel { job_id } => commands::queue::cmd_cancel(&cfg, job_id).await,
        Commands::ResolveReview {
            job_id,
            mark_published,
            release_url,
        } => commands::queue::cmd_resolve_review(&cfg, job_id, mark_published, release_url).await,
        Commands::Preflight { args } => commands::queue::cmd_preflight(&cfg, args).await,
        Commands::Analytics { action } => commands::analytics::cmd_analytics(&cfg, action).await,
    }
}

#[cfg(test)]
mod tests {
    use super::args::{AnalyticsAction, Cli, CliCropMode, CliReplyControl, Commands, WhisperAction};
    use super::commands::analytics::{is_unconfigured_platform_error, should_fail_analytics_sync};
    use super::commands::auth::{parse_youtube_local_redirect, resolve_https_redirect_uri};
    use super::commands::queue::exit_code_for_job_status;
    use super::io_safety::{
        read_secret_from_reader, validate_cli_path, MAX_STDIN_SECRET_BYTES, SRT_EXTENSIONS,
        VIDEO_EXTENSIONS,
    };
    use super::payload::{build_schedule_request, validate_publish_paths};
    use clap::Parser;
    use kanalcast_core::config::{data_dir, AppConfig};
    use kanalcast_core::models::{JobStatus, Platform, PlatformPayload, VideoProbe};
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;

    fn sample_probe(width: u32, height: u32, duration_sec: f64) -> VideoProbe {
        VideoProbe {
            path: "clip.mp4".into(),
            duration_sec,
            width,
            height,
            fps: 30.0,
            video_codec: "h264".into(),
            audio_codec: Some("aac".into()),
            size_bytes: 1_048_576,
            bitrate_kbps: 4000,
        }
    }

    #[test]
    fn cli_parses_all_17_subcommands_cleanly() {
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "status"]).unwrap().command,
            Commands::Status
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "set-secret", "LLM_API_KEY", "--stdin"])
                .unwrap()
                .command,
            Commands::SetSecret { stdin: true, .. }
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "kanalcast",
                "auth",
                "meta",
                "--redirect-uri",
                "https://example.com/callback.html",
                "--code-stdin"
            ])
            .unwrap()
            .command,
            Commands::Auth {
                code_stdin: true,
                ..
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "import", "video.mp4", "--json"])
                .unwrap()
                .command,
            Commands::Import { json: true, .. }
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "kanalcast",
                "seo",
                "video.mp4",
                "--write-srt",
                "out.srt",
                "--ai",
                "--json"
            ])
            .unwrap()
            .command,
            Commands::Seo {
                ai: true,
                json: true,
                ..
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "lint-title", "Judul Uji"])
                .unwrap()
                .command,
            Commands::LintTitle { .. }
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "test-ai"]).unwrap().command,
            Commands::TestAi
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "models"]).unwrap().command,
            Commands::Models
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "whisper", "download", "--model", "base"])
                .unwrap()
                .command,
            Commands::Whisper {
                action: WhisperAction::Download,
                ..
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "transcribe", "video.mp4", "--output", "sub.srt"])
                .unwrap()
                .command,
            Commands::Transcribe { .. }
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "kanalcast",
                "clip",
                "in.mp4",
                "out.mp4",
                "--start",
                "1.5",
                "--end",
                "15.0",
                "--mode",
                "split_top_face",
                "--pan-x",
                "0.25",
                "--srt",
                "sub.srt"
            ])
            .unwrap()
            .command,
            Commands::Clip {
                mode: CliCropMode::SplitTopFace,
                ..
            }
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "kanalcast",
                "schedule",
                "--platform",
                "threads",
                "--title",
                "Hello",
                "--text-only",
                "--reply-control",
                "mentioned_only"
            ])
            .unwrap()
            .command,
            Commands::Schedule { ref args } if args.reply_control == CliReplyControl::MentionedOnly
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "kanalcast",
                "run-queue",
                "--remote",
                "--require-encryption"
            ])
            .unwrap()
            .command,
            Commands::RunQueue {
                remote: true,
                require_encryption: true
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "queue", "--remote", "--require-encryption"])
                .unwrap()
                .command,
            Commands::Queue {
                remote: true,
                require_encryption: true
            }
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "retry", "job-123"]).unwrap().command,
            Commands::Retry { ref job_id } if job_id == "job-123"
        ));
        assert!(matches!(
            Cli::try_parse_from(["kanalcast", "cancel", "job-123"]).unwrap().command,
            Commands::Cancel { ref job_id } if job_id == "job-123"
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "kanalcast",
                "resolve-review",
                "job-123",
                "--mark-published",
                "--release-url",
                "https://youtu.be/abc"
            ])
            .unwrap()
            .command,
            Commands::ResolveReview {
                mark_published: true,
                ..
            }
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "kanalcast",
                "preflight",
                "--platform",
                "youtube",
                "--video",
                "vid.mp4",
                "--title",
                "Hello",
                "--thumbnail",
                "thumb.jpg",
                "--srt",
                "sub.srt",
                "--playlist-id",
                "PL123"
            ])
            .unwrap()
            .command,
            Commands::Preflight { ref args } if args.playlist_id.as_deref() == Some("PL123")
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "kanalcast",
                "analytics",
                "sync",
                "--push-r2",
                "--ci",
                "--require-encryption",
                "--allow-partial"
            ])
            .unwrap()
            .command,
            Commands::Analytics {
                action: AnalyticsAction::Sync {
                    push_r2: true,
                    ci: true,
                    require_encryption: true,
                    allow_partial: true
                }
            }
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "kanalcast",
                "analytics",
                "report",
                "--pull-r2",
                "--require-encryption",
                "--json"
            ])
            .unwrap()
            .command,
            Commands::Analytics {
                action: AnalyticsAction::Report {
                    pull_r2: true,
                    require_encryption: true,
                    json: true
                }
            }
        ));
    }

    #[test]
    fn value_enums_reject_typos_and_dead_flags() {
        assert!(Cli::try_parse_from(["kanalcast", "whisper", "downlaod"]).is_err());
        assert!(Cli::try_parse_from([
            "kanalcast",
            "clip",
            "in.mp4",
            "out.mp4",
            "--end",
            "10",
            "--mode",
            "invalid_crop"
        ])
        .is_err());
        assert!(Cli::try_parse_from([
            "kanalcast",
            "schedule",
            "--platform",
            "threads",
            "--title",
            "Hi",
            "--reply-control",
            "nobody"
        ])
        .is_err());
        // Dead --verifier flag was removed from `auth`.
        assert!(Cli::try_parse_from([
            "kanalcast",
            "auth",
            "tiktok",
            "--redirect-uri",
            "https://example.com/callback.html",
            "--verifier",
            "legacy"
        ])
        .is_err());
    }

    #[test]
    fn io_safety_rejects_unc_ads_reserved_traversal_data_dir_and_bad_ext() {
        assert!(validate_cli_path(Path::new(r"\\server\share\vid.mp4"), "video", Some(VIDEO_EXTENSIONS), false).is_err());
        assert!(validate_cli_path(Path::new(r"/\server\share\vid.mp4"), "video", Some(VIDEO_EXTENSIONS), false).is_err());
        assert!(validate_cli_path(Path::new("evil.exe:fake.srt"), "srt", Some(SRT_EXTENSIONS), false).is_err());
        assert!(validate_cli_path(Path::new("CON.srt"), "srt", Some(SRT_EXTENSIONS), false).is_err());
        assert!(validate_cli_path(Path::new("../secret.mp4"), "video", Some(VIDEO_EXTENSIONS), false).is_err());
        assert!(validate_cli_path(Path::new("video.exe"), "video", Some(VIDEO_EXTENSIONS), false).is_err());
        if let Ok(cfg_dir) = data_dir() {
            let inside = cfg_dir.join("config.toml");
            assert!(validate_cli_path(&inside, "import", None, false).is_err());
        }
        assert!(validate_cli_path(Path::new("clips/demo.mp4"), "video", Some(VIDEO_EXTENSIONS), false).is_ok());
        assert!(validate_cli_path(Path::new("captions/sub.SRT"), "srt", Some(SRT_EXTENSIONS), false).is_ok());
    }

    #[test]
    fn stdin_secret_reader_trims_and_enforces_size_cap() {
        let ok = read_secret_from_reader(Cursor::new(b"  sk-test-123 \r\n"), "Secret").unwrap();
        assert_eq!(ok.as_str(), "sk-test-123");

        let oversized = vec![b'a'; MAX_STDIN_SECRET_BYTES + 1];
        assert!(read_secret_from_reader(Cursor::new(oversized), "Secret").is_err());

        let bad_utf8 = vec![0xff, 0xfe, 0xfd];
        assert!(read_secret_from_reader(Cursor::new(bad_utf8), "Secret").is_err());
    }

    #[test]
    fn payload_builder_shares_identical_semantics_across_all_5_platforms() {
        let cfg = AppConfig::default();
        let vertical = sample_probe(1080, 1920, 45.0);

        for (plat_str, expected_plat) in [
            ("youtube", Platform::Youtube),
            ("instagram", Platform::Instagram),
            ("tiktok", Platform::Tiktok),
            ("facebook", Platform::Facebook),
            ("threads", Platform::Threads),
        ] {
            let cli = Cli::try_parse_from([
                "kanalcast",
                "preflight",
                "--platform",
                plat_str,
                "--video",
                "clips/clip.mp4",
                "--title",
                "Judul Episode",
                "--description",
                "Bagian 1\n---\nBagian 2",
                "--tags",
                "rust, video, shorts",
                "--thumbnail",
                "clips/thumb.jpg",
                "--srt",
                "clips/sub.srt",
                "--playlist-id",
                "PL999",
                "--topic-tag",
                "Tech",
                "--reply-control",
                "accounts_you_follow",
            ])
            .unwrap();
            let Commands::Preflight { args } = cli.command else {
                panic!("expected Preflight");
            };
            validate_publish_paths(&args).unwrap();
            let (plat, needs_video, req) =
                build_schedule_request(&args, &cfg, Some(&vertical)).unwrap();
            assert_eq!(plat, expected_plat);
            assert!(needs_video);
            assert_eq!(req.local_video_path, "clips/clip.mp4");
            match req.payload {
                PlatformPayload::Youtube(y) => {
                    assert!(y.is_short);
                    assert_eq!(y.tags, vec!["rust", "video", "shorts"]);
                    assert_eq!(y.thumbnail_path.as_deref(), Some("clips/thumb.jpg"));
                    assert_eq!(y.caption_srt_path.as_deref(), Some("clips/sub.srt"));
                    assert_eq!(y.playlist_id.as_deref(), Some("PL999"));
                }
                PlatformPayload::Facebook(f) => assert!(f.as_reel),
                PlatformPayload::Threads(t) => {
                    assert!(t.attach_video);
                    assert_eq!(t.reply_control, "accounts_you_follow");
                    assert_eq!(t.topic_tag.as_deref(), Some("Tech"));
                    assert_eq!(t.extra_posts.len(), 1);
                }
                PlatformPayload::Instagram(_) | PlatformPayload::Tiktok(_) => {}
            }
        }
    }

    #[test]
    fn auth_redirect_uri_resolution_and_validation() {
        let mut cfg = AppConfig::default();
        assert!(resolve_https_redirect_uri(None, &cfg, "Threads").is_err());

        cfg.oauth_https_redirect_uri = "https://kanalcast.example.com/callback.html".into();
        let resolved = resolve_https_redirect_uri(None, &cfg, "TikTok").unwrap();
        assert_eq!(resolved, "https://kanalcast.example.com/callback.html");

        assert!(resolve_https_redirect_uri(
            Some("http://insecure.example.com/callback.html".into()),
            &cfg,
            "Meta"
        )
        .is_err());

        let (yt_url, yt_port) = parse_youtube_local_redirect(None).unwrap();
        assert_eq!(yt_url, "http://127.0.0.1:8765/callback/youtube");
        assert_eq!(yt_port, 8765);
        assert!(parse_youtube_local_redirect(Some("http://127.0.0.1:9000/wrong".into())).is_err());
        assert!(parse_youtube_local_redirect(Some("https://evil.example.com/callback/youtube".into())).is_err());
    }

    #[test]
    fn exit_code_and_analytics_failure_policies() {
        assert_eq!(exit_code_for_job_status(JobStatus::Published), ExitCode::SUCCESS);
        assert_eq!(exit_code_for_job_status(JobStatus::ScheduledQueue), ExitCode::SUCCESS);
        assert_eq!(exit_code_for_job_status(JobStatus::Failed), ExitCode::FAILURE);
        assert_eq!(exit_code_for_job_status(JobStatus::NeedsReview), ExitCode::FAILURE);

        assert!(is_unconfigured_platform_error("Missing YOUTUBE_CLIENT_ID secret."));
        assert!(is_unconfigured_platform_error("Threads not configured yet"));
        // API error containing word "Missing" in a non-credential sense must NOT be ignored!
        assert!(!is_unconfigured_platform_error("Graph API 400: Missing required field video_id"));

        // Partial failure fails by default, succeeds only with --allow-partial.
        let partial = vec![
            ("youtube".into(), 10, None),
            ("instagram".into(), 0, Some("Graph API 500 timeout".into())),
            ("tiktok".into(), 0, Some("Missing TIKTOK_REFRESH_TOKEN".into())),
        ];
        assert!(should_fail_analytics_sync(&partial, false));
        assert!(!should_fail_analytics_sync(&partial, true));

        // All configured platforms failing still fails even with --allow-partial.
        let all_err = vec![
            ("youtube".into(), 0, Some("HTTP 429 rate limited".into())),
            ("tiktok".into(), 0, Some("TikTok not configured".into())),
        ];
        assert!(should_fail_analytics_sync(&all_err, true));

        // Only unconfigured platforms -> succeeds.
        let none_configured = vec![
            ("youtube".into(), 0, Some("YouTube not configured".into())),
            ("threads".into(), 0, Some("Missing THREADS_ACCESS_TOKEN".into())),
        ];
        assert!(!should_fail_analytics_sync(&none_configured, false));
    }

    #[test]
    fn validate_publish_paths_rejects_bad_thumbnail_or_srt() {
        let cli = Cli::try_parse_from([
            "kanalcast",
            "schedule",
            "--platform",
            "youtube",
            "--video",
            "clips/vid.mp4",
            "--title",
            "Hi",
            "--thumbnail",
            "clips/evil.exe",
        ])
        .unwrap();
        let Commands::Schedule { args } = cli.command else {
            panic!("expected Schedule");
        };
        assert!(validate_publish_paths(&args).is_err());

        let mut ok_args = args;
        ok_args.thumbnail = Some(PathBuf::from("clips/thumb.webp"));
        ok_args.srt = Some(PathBuf::from("clips/sub.srt"));
        assert!(validate_publish_paths(&ok_args).is_ok());
    }
}
