use crate::args::WhisperAction;
use crate::io_safety::read_secret_from_stdin;
use anyhow::Result;
use kanalcast_core::config::{AppConfig, SecretKey, SecretStore, Zeroizing};
use kanalcast_core::http::sanitize_error_text;
use kanalcast_core::media::MediaEngine;
use kanalcast_core::seo::{fetch_available_models, test_llm_connection};
use kanalcast_core::whisper::{download_offline_bundle, whisper_status};
use std::process::ExitCode;

pub async fn cmd_status(cfg: &AppConfig) -> Result<ExitCode> {
    let cfg_bg = cfg.clone();
    let (ff, statuses) = tokio::task::spawn_blocking(move || {
        let media = MediaEngine::from_config(&cfg_bg);
        let ff = media
            .check_ffmpeg()
            .unwrap_or_else(|e| format!("NOT FOUND ({})", sanitize_error_text(&e.to_string(), 300)));
        let statuses = SecretStore::status_report(&cfg_bg);
        (ff, statuses)
    })
    .await?;

    println!("KanalCast v{}", env!("CARGO_PKG_VERSION"));
    println!("Timezone : {}", cfg.timezone);
    println!("FFmpeg   : {ff}");
    println!("\nConnected Services:");
    for st in statuses {
        let badge = if st.configured && st.has_token {
            "READY"
        } else if st.has_token {
            "NEEDS ID"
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
    Ok(ExitCode::SUCCESS)
}

pub async fn cmd_set_secret(key: String, value: Option<String>, stdin: bool) -> Result<ExitCode> {
    let sk = SecretKey::from_name(&key).ok_or_else(|| {
        anyhow::anyhow!(
            "Unknown secret key '{key}'. See .env.example for valid secret key names."
        )
    })?;
    let secret_val: Zeroizing<String> = if stdin || value.is_none() {
        tokio::task::spawn_blocking(|| read_secret_from_stdin("Secret value")).await??
    } else {
        eprintln!(
            "Warning: passing secrets via CLI arguments can expose them in shell history. Prefer piping via `--stdin`."
        );
        Zeroizing::new(value.unwrap_or_default().trim().to_string())
    };
    let is_empty = secret_val.is_empty();
    SecretStore::set_async(sk, secret_val.as_str().to_string()).await?;
    drop(secret_val);
    if matches!(
        sk,
        SecretKey::YoutubeRefreshToken
            | SecretKey::MetaAccessToken
            | SecretKey::ThreadsAccessToken
            | SecretKey::TiktokRefreshToken
    ) {
        let _ = tokio::task::spawn_blocking(move || {
            let _ = AppConfig::update(|c| match sk {
                SecretKey::YoutubeRefreshToken => {
                    c.youtube_token_expires_at = None;
                    c.youtube_token_mode.clear();
                }
                SecretKey::MetaAccessToken => {
                    c.meta_token_expires_at = None;
                }
                SecretKey::ThreadsAccessToken => {
                    c.threads_token_expires_at = None;
                }
                SecretKey::TiktokRefreshToken => {
                    c.tiktok_token_expires_at = None;
                }
                _ => {}
            });
        })
        .await;
    }
    if is_empty {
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
    Ok(ExitCode::SUCCESS)
}

pub async fn cmd_test_ai(cfg: &AppConfig) -> Result<ExitCode> {
    let summary = test_llm_connection(cfg).await?;
    println!("{summary}");
    Ok(ExitCode::SUCCESS)
}

pub async fn cmd_models(cfg: &AppConfig) -> Result<ExitCode> {
    let api_key =
        SecretStore::llm_api_key_for_provider_async(cfg.clone(), cfg.llm_provider.clone()).await;
    let base = if cfg.llm_provider.eq_ignore_ascii_case("openai_compatible") {
        Some(cfg.llm_base_url.as_str())
    } else {
        None
    };
    let models = fetch_available_models(&cfg.llm_provider, base, api_key.as_deref()).await?;
    for m in models {
        println!("{m}");
    }
    Ok(ExitCode::SUCCESS)
}

pub async fn cmd_whisper(cfg: &AppConfig, action: WhisperAction, model: String) -> Result<ExitCode> {
    match action {
        WhisperAction::Download => {
            let mut candidate_cfg = cfg.clone();
            candidate_cfg.whisper_mode = "offline".into();
            candidate_cfg.whisper_offline_model = model.clone();

            let mut last_pct = 255u8;
            let st = download_offline_bundle(&candidate_cfg, &model, |p| {
                if p.percent != last_pct && (p.percent % 10 == 0 || p.percent == 100) {
                    last_pct = p.percent;
                    eprintln!(
                        "[whisper] {}: {}% ({:.1}/{:.1} MB)",
                        p.stage, p.percent, p.downloaded_mb, p.total_mb
                    );
                }
            })
            .await?;

            // Persist config ONLY after download & SHA-256 verification succeed.
            let model_save = model.clone();
            tokio::task::spawn_blocking(move || {
                AppConfig::update(|c| {
                    c.whisper_mode = "offline".into();
                    c.whisper_offline_model = model_save;
                })
            })
            .await??;

            println!("{}", serde_json::to_string_pretty(&st)?);
        }
        WhisperAction::Status => {
            let cfg_bg = cfg.clone();
            let st = tokio::task::spawn_blocking(move || whisper_status(&cfg_bg)).await?;
            println!("{}", serde_json::to_string_pretty(&st)?);
        }
    }
    Ok(ExitCode::SUCCESS)
}
