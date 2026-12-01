use chrono::{DateTime, Duration, Utc};
use kanalcast_core::analytics::build_algorithm_report_with_realtime;
use kanalcast_core::config::{data_dir, db_path, url_origin_key, AppConfig, SecretKey, SecretStore};
use kanalcast_core::db::Database;
use kanalcast_core::http::{validate_https_redirect_uri, validate_outbound_api_base_url};
use kanalcast_core::media::{validate_for_platform_with_short, MediaEngine};
use kanalcast_core::models::{
    AlgorithmReport, AudioPeak, ChapterMarker, ClipPreset, ClipResult, ContentTemplate,
    EncoderCapabilities, FaceTrackResult, JobStatus, MontagePlan, Platform,
    PlatformCredentialStatus, ProjectImport, ScheduledJob, SeoPackage, TitleScore,
    TranscriptResult, TrendRadarReport, VisionStatus, WhisperStatus, WordTimestamp,
    YoutubeTrendingPulse, YoutubeTrendingSample,
};
use kanalcast_core::platforms::meta::MetaClient;
use kanalcast_core::platforms::threads::ThreadsClient;
use kanalcast_core::platforms::tiktok::TiktokClient;
use kanalcast_core::platforms::youtube::YoutubeClient;
use kanalcast_core::platforms::{
    accept_oauth_code_for_path, bind_oauth_listener, constant_time_eq, extract_oauth_code,
    extract_oauth_state, generate_pkce, generate_pkce_hex,
};
use kanalcast_core::scheduler::{
    reschedule_job, retry_job, run_due_queue, schedule_job, sync_all_analytics, sync_queue_with_r2,
    validate_r2_media_key, AnalyticsSyncSummary, QueueRunSummary, ScheduleRequest,
};
use kanalcast_core::seo::{
    detect_ai_highlight_montages, detect_ai_viral_clips_with_peaks, detect_chapters_from_srt,
    enhance_seo_with_llm, fetch_available_models, generate_seo_package, import_project,
    resolve_openai_models_url, score_title, test_llm_connection, transcribe_video_to_srt,
};
use kanalcast_core::storage::R2Client;
use kanalcast_core::tracker::TrackOptions;
use kanalcast_core::trends::{analyze_trends_with_ai, fetch_trend_radar};
use kanalcast_core::vision::{
    delete_vision_model, download_vision_pack, inspect_vision_status, normalize_model_tier,
    normalize_subject_mode,
};
use kanalcast_core::whisper::{
    delete_offline_model, download_offline_bundle, load_words_sidecar, save_words_sidecar,
    transcribe_video_detailed, whisper_status,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

struct DbState(Arc<Database>);

struct OAuthCancelState(Mutex<Option<tokio::sync::oneshot::Sender<()>>>);

#[derive(Debug, Clone)]
struct ManualOAuthPending {
    provider: String,
    redirect_uri: String,
    state: String,
    verifier: Option<String>,
    expires_at: DateTime<Utc>,
}

struct ManualOAuthState(Mutex<Option<ManualOAuthPending>>);

#[derive(Debug, Serialize)]
pub struct MetaDiscoveryResponse {
    pub page_id: Option<String>,
    pub page_name: Option<String>,
    pub ig_user_id: Option<String>,
    pub ig_username: Option<String>,
    pub pages_found: usize,
    pub diagnostic: Option<String>,
    pub config: AppConfig,
    pub credentials: Vec<PlatformCredentialStatus>,
}

#[derive(Debug, Serialize)]
pub struct OAuthManualStart {
    pub provider: String,
    pub auth_url: String,
    pub state: String,
    pub verifier: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OAuthCompleteResult {
    pub provider: String,
    pub message: String,
    pub config: AppConfig,
    pub credentials: Vec<PlatformCredentialStatus>,
}

#[derive(Debug, Serialize)]
pub struct SystemStatus {
    pub version: String,
    pub ffmpeg_version: Option<String>,
    pub ffmpeg_error: Option<String>,
    pub config: AppConfig,
    pub credentials: Vec<PlatformCredentialStatus>,
    pub whisper_status: WhisperStatus,
    /// Names of secrets currently saved in Keyring/env (values are never exposed).
    pub saved_secret_keys: Vec<String>,
    /// Safe redacted previews (e.g. `sk-a••••Ikfr` or `INVALID_URL`) per saved secret key.
    pub saved_secret_hints: std::collections::HashMap<String, String>,
}

fn map_err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn normalize_path_for_compare(path: &Path) -> PathBuf {
    let mut existing: Option<PathBuf> = None;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = path;
    loop {
        if cursor.exists() {
            if let Ok(canon) = std::fs::canonicalize(cursor) {
                existing = Some(canon);
                break;
            }
        }
        let Some(name) = cursor.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            break;
        };
        if parent.as_os_str().is_empty() {
            break;
        }
        cursor = parent;
    }
    let mut out = existing.unwrap_or_else(|| path.to_path_buf());
    for part in tail.into_iter().rev() {
        out.push(part);
    }
    #[cfg(windows)]
    {
        let raw = out.to_string_lossy();
        let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
        PathBuf::from(stripped.to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        out
    }
}

fn is_inside_data_dir(path: &Path) -> bool {
    let Ok(cfg_dir) = data_dir() else {
        return false;
    };
    let norm_dir = normalize_path_for_compare(&cfg_dir);
    let norm_target = normalize_path_for_compare(path);
    norm_target.starts_with(&norm_dir)
}

fn reject_unsafe_ipc_path(path: &Path, label: &str, reject_symlink: bool) -> Result<(), String> {
    let s = path.to_string_lossy();
    let trimmed = s.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.starts_with(r"\\")
        || trimmed.starts_with("//")
    {
        return Err(format!("Invalid or network UNC path for {label}."));
    }
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!("Parent traversal ('..') is not allowed in {label} path."));
    }
    if reject_symlink {
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return Err(format!("Symlinks are not allowed for {label}."));
            }
        }
    }
    Ok(())
}

fn validate_allowed_extension(path: &Path, allowed: &[&str], label: &str) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !allowed.iter().any(|a| *a == ext) {
        return Err(format!(
            "Unsupported {label} file extension '.{ext}'. Allowed: {}.",
            allowed.join(", ")
        ));
    }
    Ok(())
}

fn validate_binary_name(bin: &str, expected_stem: &str) -> Result<(), String> {
    let trimmed = bin.trim();
    if trimmed.is_empty() {
        return Err(format!("{expected_stem} binary path cannot be empty."));
    }
    // Reject Windows UNC network shares (`\\host\share\...`) to prevent NTLM leaks & remote execution.
    if trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
        return Err(format!(
            "Network UNC paths are not allowed for '{expected_stem}'."
        ));
    }
    let path = Path::new(trimmed);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let expected_exe = format!("{expected_stem}.exe");
    if file_name != expected_stem && file_name != expected_exe {
        return Err(format!(
            "Binary filename must be exactly '{expected_stem}' or '{expected_exe}' (got '{file_name}')."
        ));
    }
    if (trimmed.contains('\\') || trimmed.contains('/')) && !path.is_file() {
        return Err(format!(
            "Configured {expected_stem} binary path does not point to an existing file."
        ));
    }
    Ok(())
}

fn allow_asset_if_media(app: &tauri::AppHandle, path_str: &str) {
    let p = Path::new(path_str);
    if path_str.trim().is_empty() || is_inside_data_dir(p) {
        return;
    }
    let allowed = ["mp4", "mov", "mkv", "webm", "jpg", "jpeg", "png", "webp"];
    if validate_allowed_extension(p, &allowed, "media").is_ok() {
        let _ = app.asset_protocol_scope().allow_file(p);
    }
}

#[tauri::command]
async fn allow_media_preview_cmd(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let p = PathBuf::from(path.trim());
    reject_unsafe_ipc_path(&p, "media preview", true)?;
    if is_inside_data_dir(&p) {
        return Err("Refusing to expose internal KanalCast config directory.".into());
    }
    let canon = std::fs::canonicalize(&p)
        .map_err(|_| "Media preview file does not exist.".to_string())?;
    if is_inside_data_dir(&canon) {
        return Err("Refusing to expose internal KanalCast config directory.".into());
    }
    validate_allowed_extension(
        &canon,
        &["mp4", "mov", "mkv", "webm", "jpg", "jpeg", "png", "webp"],
        "media preview",
    )?;
    app.asset_protocol_scope()
        .allow_file(&canon)
        .map_err(map_err)
}

#[tauri::command]
async fn get_system_status() -> Result<SystemStatus, String> {
    tokio::task::spawn_blocking(|| {
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        let (ffmpeg_version, ffmpeg_error) = match media.check_ffmpeg() {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let (credentials, saved_secret_keys, saved_secret_hints) =
            SecretStore::status_and_saved_key_hints(&cfg);
        let w_status = whisper_status(&cfg);
        Ok(SystemStatus {
            version: env!("CARGO_PKG_VERSION").to_string(),
            ffmpeg_version,
            ffmpeg_error,
            config: cfg,
            credentials,
            whisper_status: w_status,
            saved_secret_keys,
            saved_secret_hints,
        })
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn save_app_config(config: AppConfig) -> Result<AppConfig, String> {
    validate_binary_name(&config.ffmpeg_bin, "ffmpeg")?;
    validate_binary_name(&config.ffprobe_bin, "ffprobe")?;
    if !config.llm_base_url.trim().is_empty() {
        validate_outbound_api_base_url(&config.llm_base_url, "AI Base URL").map_err(map_err)?;
    }
    if !config.whisper_base_url.trim().is_empty() {
        validate_outbound_api_base_url(&config.whisper_base_url, "Whisper Base URL")
            .map_err(map_err)?;
    }
    if !config.oauth_https_redirect_uri.trim().is_empty() {
        validate_https_redirect_uri(&config.oauth_https_redirect_uri).map_err(map_err)?;
    }
    tokio::task::spawn_blocking(move || {
        if let Ok(prev) = AppConfig::load() {
            // Migrate any stored legacy `LLM_API_KEY` into the previous provider's isolated slot
            // before switching providers so it can never be sent to a new provider/host.
            SecretStore::migrate_legacy_llm_key_on_provider_change(
                &prev.llm_provider,
                &config.llm_provider,
            );
            // Invalidate custom OpenAI-Compatible key if the saved custom host origin changed
            // (SettingsView writes the new key immediately after `save_app_config` when replacing).
            if prev.llm_provider.eq_ignore_ascii_case("openai_compatible")
                && config.llm_provider.eq_ignore_ascii_case("openai_compatible")
                && !prev.llm_base_url.trim().is_empty()
                && url_origin_key(&prev.llm_base_url) != url_origin_key(&config.llm_base_url)
            {
                let _ = SecretStore::delete(SecretKey::LlmApiKeyCompatible);
            }
            // Invalidate dedicated Whisper key if the Whisper host origin changed.
            let prev_w_origin = if prev.whisper_base_url.trim().is_empty() {
                Some("https://api.openai.com".to_string())
            } else {
                url_origin_key(&prev.whisper_base_url)
            };
            let next_w_origin = if config.whisper_base_url.trim().is_empty() {
                Some("https://api.openai.com".to_string())
            } else {
                url_origin_key(&config.whisper_base_url)
            };
            if prev_w_origin != next_w_origin {
                let _ = SecretStore::delete(SecretKey::WhisperApiKey);
            }
        }
        config.save().map_err(map_err)?;
        AppConfig::load().map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn save_secret_cmd(
    key: String,
    value: String,
) -> Result<Vec<PlatformCredentialStatus>, String> {
    let sk = SecretKey::from_name(&key).ok_or_else(|| format!("Unknown secret key '{key}'"))?;
    tokio::task::spawn_blocking(move || {
        SecretStore::set(sk, &value).map_err(map_err)?;
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok(SecretStore::status_report(&cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn reveal_secret_cmd(key: String) -> Result<Option<String>, String> {
    let sk = SecretKey::from_name(&key).ok_or_else(|| format!("Unknown secret key '{key}'"))?;
    if !sk.is_revealable_in_ui() {
        return Err(format!(
            "Secret '{key}' is write-only and cannot be revealed via the UI."
        ));
    }
    tokio::task::spawn_blocking(move || Ok(SecretStore::get_stored_only(sk)))
        .await
        .map_err(map_err)?
}

#[tauri::command]
fn oauth_cancel_localhost_cmd(cancel_state: tauri::State<'_, OAuthCancelState>) -> Result<(), String> {
    if let Ok(mut guard) = cancel_state.0.lock() {
        if let Some(tx) = guard.take() {
            let _ = tx.send(());
        }
    }
    Ok(())
}

#[tauri::command]
async fn oauth_login_localhost_cmd(
    app: tauri::AppHandle,
    cancel_state: tauri::State<'_, OAuthCancelState>,
    provider: String,
) -> Result<OAuthCompleteResult, String> {
    let prov = provider.trim().to_ascii_lowercase();
    let mut cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;

    // Cancel any previous localhost listener and give the OS a moment to release port 8765.
    let had_prev = {
        let mut guard = cancel_state
            .0
            .lock()
            .map_err(|_| "OAuth state lock poisoned".to_string())?;
        if let Some(prev_tx) = guard.take() {
            let _ = prev_tx.send(());
            true
        } else {
            false
        }
    };
    if had_prev {
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    }

    // Prepare client + OAuth URL BEFORE binding listener so missing secrets fail immediately.
    let (auth_url, redirect_uri, state, pkce_ver) = match prov.as_str() {
        "youtube" | "yt" => {
            let yt = YoutubeClient::from_config(&cfg).map_err(map_err)?;
            let redir = "http://127.0.0.1:8765/callback/youtube".to_string();
            let (ver, ch, st) = generate_pkce();
            let url = yt.build_auth_url(&redir, &st, &ch);
            (url, redir, st, Some(ver))
        }
        "meta" | "instagram" | "facebook" => {
            let meta = MetaClient::from_config(&cfg).map_err(map_err)?;
            let redir = "http://127.0.0.1:8765/callback/meta".to_string();
            let (_ver, _ch, st) = generate_pkce();
            let url = meta.build_auth_url(&redir, &st);
            (url, redir, st, None)
        }
        other => {
            return Err(format!(
                "Provider '{other}' does not use localhost OAuth. Use the HTTPS callback flow for Threads or TikTok."
            ));
        }
    };

    let mut listener_opt = None;
    let mut last_bind_err = String::new();
    for _ in 0..6 {
        match bind_oauth_listener(8765).await {
            Ok(l) => {
                listener_opt = Some(l);
                break;
            }
            Err(e) => {
                last_bind_err = e.to_string();
                tokio::time::sleep(std::time::Duration::from_millis(75)).await;
            }
        }
    }
    let listener = listener_opt.ok_or(last_bind_err)?;

    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut guard = cancel_state
            .0
            .lock()
            .map_err(|_| "OAuth state lock poisoned".to_string())?;
        *guard = Some(tx);
    }

    app.opener()
        .open_url(&auth_url, None::<&str>)
        .map_err(|e| format!("Failed to open browser for OAuth: {e}"))?;

    let expected_cb_path = url::Url::parse(&redirect_uri)
        .ok()
        .map(|u| u.path().to_string());
    let auth_code =
        accept_oauth_code_for_path(listener, 8765, &state, expected_cb_path.as_deref(), Some(rx))
            .await
            .map_err(map_err)?;

    let message = match prov.as_str() {
        "youtube" | "yt" => {
            let yt = YoutubeClient::from_config(&cfg).map_err(map_err)?;
            let meta = yt
                .exchange_code_with_meta(&auth_code, &redirect_uri, pkce_ver.as_deref().unwrap_or(""))
                .await
                .map_err(map_err)?;
            SecretStore::set(SecretKey::YoutubeRefreshToken, &meta.refresh_token)
                .map_err(map_err)?;
            if let Some(sec) = meta.refresh_expires_in {
                cfg.youtube_token_mode = "testing".into();
                cfg.youtube_token_expires_at =
                    Some((Utc::now() + chrono::Duration::seconds(sec as i64)).to_rfc3339());
                cfg.save().map_err(map_err)?;
                "YouTube connected (Testing mode: 7-day token detected and saved).".to_string()
            } else {
                cfg.youtube_token_mode = "production".into();
                cfg.youtube_token_expires_at = None;
                cfg.save().map_err(map_err)?;
                "YouTube connected (Production mode: long-lived token saved securely).".to_string()
            }
        }
        _ => {
            let meta = MetaClient::from_config(&cfg).map_err(map_err)?;
            let (long_token, expires_in) = meta
                .exchange_code_for_long_lived_with_meta(&auth_code, &redirect_uri)
                .await
                .map_err(map_err)?;
            SecretStore::set(SecretKey::MetaAccessToken, &long_token).map_err(map_err)?;
            cfg.meta_token_expires_at =
                expires_in.map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
            let mut auto_note = String::new();
            if cfg.meta_page_id.is_empty() || cfg.meta_ig_user_id.is_empty() {
                let disc = meta.discover_page_and_ig_ids_detailed(&long_token).await;
                let mut found_id = false;
                if cfg.meta_page_id.is_empty() {
                    if let Some(id) = disc.page_id {
                        cfg.meta_page_id = id;
                        found_id = true;
                    }
                }
                if cfg.meta_ig_user_id.is_empty() {
                    if let Some(id) = disc.ig_user_id {
                        cfg.meta_ig_user_id = id;
                        found_id = true;
                    }
                }
                if found_id && disc.diagnostic.is_none() {
                    auto_note = " Page & IG IDs auto-detected.".to_string();
                } else if let Some(diag) = disc.diagnostic {
                    auto_note = format!(" {diag}");
                }
            }
            cfg.save().map_err(map_err)?;
            format!("Meta connected (60-day token saved securely).{auto_note}")
        }
    };

    let reloaded = AppConfig::load().unwrap_or(cfg);
    let credentials = SecretStore::status_report(&reloaded);
    Ok(OAuthCompleteResult {
        provider: prov,
        message,
        config: reloaded,
        credentials,
    })
}

#[tauri::command]
fn oauth_cancel_manual_cmd(
    manual_state: tauri::State<'_, ManualOAuthState>,
) -> Result<(), String> {
    if let Ok(mut guard) = manual_state.0.lock() {
        *guard = None;
    }
    Ok(())
}

#[tauri::command]
fn oauth_start_manual_cmd(
    app: tauri::AppHandle,
    manual_state: tauri::State<'_, ManualOAuthState>,
    provider: String,
    redirect_uri: String,
) -> Result<OAuthManualStart, String> {
    let prov = provider.trim().to_ascii_lowercase();
    let redir = redirect_uri.trim().to_string();
    validate_https_redirect_uri(&redir).map_err(map_err)?;

    let mut cfg = AppConfig::load().map_err(map_err)?;
    let (canonical_prov, auth_url, state, verifier) = match prov.as_str() {
        "meta" | "instagram" | "facebook" => {
            let meta = MetaClient::from_config(&cfg).map_err(map_err)?;
            let (_ver, _ch, st) = generate_pkce();
            ("meta".to_string(), meta.build_auth_url(&redir, &st), st, None)
        }
        "threads" | "th" => {
            let th = ThreadsClient::from_config(&cfg).map_err(map_err)?;
            let (_ver, _ch, st) = generate_pkce();
            ("threads".to_string(), th.build_auth_url(&redir, &st), st, None)
        }
        "tiktok" | "tt" => {
            let tt = TiktokClient::from_env_or_store().map_err(map_err)?;
            // TikTok OAuth v2 requires lowercase hexadecimal SHA-256 PKCE code_challenge.
            let (ver, ch, st) = generate_pkce_hex();
            (
                "tiktok".to_string(),
                tt.build_auth_url(&redir, &st, &ch),
                st,
                Some(ver),
            )
        }
        other => {
            return Err(format!(
                "Unsupported manual OAuth provider '{other}'. Expected meta, threads, or tiktok."
            ));
        }
    };

    if cfg.oauth_https_redirect_uri != redir {
        cfg.oauth_https_redirect_uri = redir.clone();
        cfg.save().map_err(map_err)?;
    }

    {
        let mut guard = manual_state
            .0
            .lock()
            .map_err(|_| "Manual OAuth state lock poisoned".to_string())?;
        *guard = Some(ManualOAuthPending {
            provider: canonical_prov.clone(),
            redirect_uri: redir,
            state: state.clone(),
            verifier,
            expires_at: Utc::now() + Duration::minutes(10),
        });
    }

    app.opener()
        .open_url(&auth_url, None::<&str>)
        .map_err(|e| format!("Failed to open browser for OAuth: {e}"))?;

    // Keep PKCE verifier server-side only; never expose it back to the webview.
    Ok(OAuthManualStart {
        provider: canonical_prov,
        auth_url,
        state,
        verifier: None,
    })
}

#[tauri::command]
async fn oauth_complete_manual_cmd(
    manual_state: tauri::State<'_, ManualOAuthState>,
    provider: String,
    redirect_uri: String,
    code_or_url: String,
    verifier: Option<String>,
) -> Result<OAuthCompleteResult, String> {
    let prov = match provider.trim().to_ascii_lowercase().as_str() {
        "meta" | "instagram" | "facebook" => "meta".to_string(),
        "threads" | "th" => "threads".to_string(),
        "tiktok" | "tt" => "tiktok".to_string(),
        other => return Err(format!("Unsupported manual OAuth provider '{other}'.")),
    };
    let code = extract_oauth_code(&code_or_url);
    if code.is_empty() {
        return Err(
            "Authorization code is empty. Paste the full redirected URL or ?code= value."
                .to_string(),
        );
    }

    let pending = {
        let guard = manual_state
            .0
            .lock()
            .map_err(|_| "Manual OAuth state lock poisoned".to_string())?;
        guard.clone()
    };

    let pend = pending
        .as_ref()
        .filter(|p| p.provider == prov)
        .ok_or_else(|| {
            "No active OAuth Step 1 session found for this provider. Click Step 1 first.".to_string()
        })?;
    if Utc::now() > pend.expires_at {
        if let Ok(mut guard) = manual_state.0.lock() {
            *guard = None;
        }
        return Err("OAuth Step 1 session expired (>10 minutes). Click Step 1 again.".to_string());
    }

    let got_state = extract_oauth_state(&code_or_url).ok_or_else(|| {
        "Missing OAuth 'state' parameter. Click 'Copy Full URL' on the callback page (including ?code=...&state=...) and paste the full URL here."
            .to_string()
    })?;
    if pend.state.is_empty() || !constant_time_eq(&got_state, &pend.state) {
        return Err(
            "OAuth state mismatch (possible CSRF or stale login link). Start Step 1 again."
                .to_string(),
        );
    }

    let redir = pend.redirect_uri.clone();
    let _ = redirect_uri;
    let effective_verifier = pend.verifier.clone().or(verifier);

    let mut cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;

    let message = match prov.as_str() {
        "meta" => {
            let meta = MetaClient::from_config(&cfg).map_err(map_err)?;
            let (long_token, expires_in) = meta
                .exchange_code_for_long_lived_with_meta(&code, &redir)
                .await
                .map_err(map_err)?;
            SecretStore::set(SecretKey::MetaAccessToken, &long_token).map_err(map_err)?;
            cfg.meta_token_expires_at =
                expires_in.map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
            let mut auto_note = String::new();
            if cfg.meta_page_id.is_empty() || cfg.meta_ig_user_id.is_empty() {
                let disc = meta.discover_page_and_ig_ids_detailed(&long_token).await;
                let mut found_id = false;
                if cfg.meta_page_id.is_empty() {
                    if let Some(id) = disc.page_id {
                        cfg.meta_page_id = id;
                        found_id = true;
                    }
                }
                if cfg.meta_ig_user_id.is_empty() {
                    if let Some(id) = disc.ig_user_id {
                        cfg.meta_ig_user_id = id;
                        found_id = true;
                    }
                }
                if found_id && disc.diagnostic.is_none() {
                    auto_note = " Page & IG IDs auto-detected.".to_string();
                } else if let Some(diag) = disc.diagnostic {
                    auto_note = format!(" {diag}");
                }
            }
            cfg.save().map_err(map_err)?;
            format!("Meta connected (60-day token saved securely).{auto_note}")
        }
        "threads" => {
            let th = ThreadsClient::from_config(&cfg).map_err(map_err)?;
            let (long_token, user_id, expires_in) = th
                .exchange_code_for_long_lived_with_meta(&code, &redir)
                .await
                .map_err(map_err)?;
            SecretStore::set(SecretKey::ThreadsAccessToken, &long_token).map_err(map_err)?;
            if !user_id.is_empty() {
                cfg.threads_user_id = user_id;
            }
            cfg.threads_token_expires_at =
                expires_in.map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
            cfg.save().map_err(map_err)?;
            "Threads connected. 60-day token and User ID saved securely.".to_string()
        }
        _ => {
            let tt = TiktokClient::from_env_or_store().map_err(map_err)?;
            let ver = effective_verifier
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| "Missing PKCE verifier. Start Step 1 again first.".to_string())?;
            let meta = tt
                .exchange_code_with_meta(&code, &redir, &ver)
                .await
                .map_err(map_err)?;
            SecretStore::set(SecretKey::TiktokRefreshToken, &meta.refresh_token)
                .map_err(map_err)?;
            if !meta.open_id.is_empty() {
                cfg.tiktok_open_id = meta.open_id;
            }
            cfg.tiktok_token_expires_at = meta
                .refresh_expires_in
                .map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
            cfg.save().map_err(map_err)?;
            "TikTok connected. Refresh token and Open ID saved securely.".to_string()
        }
    };

    if let Ok(mut guard) = manual_state.0.lock() {
        *guard = None;
    }

    let reloaded = AppConfig::load().unwrap_or(cfg);
    let credentials = SecretStore::status_report(&reloaded);
    Ok(OAuthCompleteResult {
        provider: prov,
        message,
        config: reloaded,
        credentials,
    })
}

#[tauri::command]
async fn discover_meta_ids_cmd() -> Result<MetaDiscoveryResponse, String> {
    let mut cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let token = SecretStore::get(SecretKey::MetaAccessToken).ok_or_else(|| {
        "Meta access token not found. Sign in to Meta first.".to_string()
    })?;
    let meta = MetaClient::from_config(&cfg).map_err(map_err)?;
    let disc = meta.discover_page_and_ig_ids_detailed(&token).await;

    let mut changed = false;
    if let Some(ref pid) = disc.page_id {
        if cfg.meta_page_id != *pid {
            cfg.meta_page_id = pid.clone();
            changed = true;
        }
    }
    if let Some(ref iid) = disc.ig_user_id {
        if cfg.meta_ig_user_id != *iid {
            cfg.meta_ig_user_id = iid.clone();
            changed = true;
        }
    }
    if changed {
        cfg.save().map_err(map_err)?;
    }

    let reloaded = AppConfig::load().unwrap_or(cfg);
    let credentials = SecretStore::status_report(&reloaded);
    Ok(MetaDiscoveryResponse {
        page_id: disc.page_id,
        page_name: disc.page_name,
        ig_user_id: disc.ig_user_id,
        ig_username: disc.ig_username,
        pages_found: disc.pages_found,
        diagnostic: disc.diagnostic,
        config: reloaded,
        credentials,
    })
}

#[tauri::command]
async fn oauth_refresh_threads_cmd() -> Result<OAuthCompleteResult, String> {
    let mut cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let th = ThreadsClient::from_config(&cfg).map_err(map_err)?;
    let (refreshed, expires_in) = th.refresh_long_lived_token().await.map_err(map_err)?;
    SecretStore::set(SecretKey::ThreadsAccessToken, &refreshed).map_err(map_err)?;
    cfg.threads_token_expires_at =
        expires_in.map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
    cfg.save().map_err(map_err)?;
    let reloaded = AppConfig::load().unwrap_or(cfg);
    let credentials = SecretStore::status_report(&reloaded);
    Ok(OAuthCompleteResult {
        provider: "threads".into(),
        message: "Threads token extended for another 60 days.".into(),
        config: reloaded,
        credentials,
    })
}

#[tauri::command]
async fn test_llm_cmd() -> Result<String, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    test_llm_connection(&cfg).await.map_err(map_err)
}

#[tauri::command]
async fn transcribe_video_srt_cmd(video_path: String) -> Result<String, String> {
    let vp = PathBuf::from(&video_path);
    if is_inside_data_dir(&vp) {
        return Err("Refusing to read files inside KanalCast config directory.".into());
    }
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    transcribe_video_to_srt(&vp, &cfg).await.map_err(map_err)
}

#[tauri::command]
async fn transcribe_video_detailed_cmd(
    video_path: String,
    save_srt_path: Option<String>,
) -> Result<TranscriptResult, String> {
    let vp = PathBuf::from(&video_path);
    if is_inside_data_dir(&vp) {
        return Err("Refusing to read files inside KanalCast config directory.".into());
    }
    let save_p = if let Some(ref raw) = save_srt_path {
        let p = PathBuf::from(raw.trim());
        if is_inside_data_dir(&p) {
            return Err("Refusing to write files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(&p, &["srt", "vtt"], "subtitle")?;
        Some(p)
    } else {
        None
    };

    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let result = transcribe_video_detailed(&vp, &cfg).await.map_err(map_err)?;

    if let Some(sp) = save_p {
        let srt_copy = result.srt.clone();
        let words_copy = result.words.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(parent) = sp.parent() {
                std::fs::create_dir_all(parent).map_err(map_err)?;
            }
            std::fs::write(&sp, &srt_copy).map_err(map_err)?;
            let _ = save_words_sidecar(&sp, &words_copy);
            Ok::<(), String>(())
        })
        .await
        .map_err(map_err)??;
    }

    Ok(result)
}

#[tauri::command]
async fn detect_encoders_cmd() -> Result<EncoderCapabilities, String> {
    tokio::task::spawn_blocking(|| {
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        Ok(media.detect_encoders())
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn detect_audio_peaks_cmd(video_path: String) -> Result<Vec<AudioPeak>, String> {
    let vp = PathBuf::from(&video_path);
    if is_inside_data_dir(&vp) {
        return Err("Refusing to read media inside KanalCast config directory.".into());
    }
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        media.detect_audio_peaks(&vp).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn reveal_in_folder_cmd(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
        return Err("Invalid local path.".into());
    }
    let p = PathBuf::from(trimmed);
    if is_inside_data_dir(&p) {
        return Err("Refusing to reveal internal KanalCast config directory.".into());
    }
    if !p.exists() {
        return Err("Target file or folder does not exist.".into());
    }
    app.opener().reveal_item_in_dir(&p).map_err(map_err)
}

#[tauri::command]
async fn fetch_llm_models_cmd(
    provider: String,
    base_url: Option<String>,
    use_whisper_key: Option<bool>,
) -> Result<Vec<String>, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let use_whisper = use_whisper_key.unwrap_or(false);
    let prov = provider.trim().to_ascii_lowercase();
    let req_base = base_url
        .as_deref()
        .unwrap_or("")
        .trim()
        .trim_end_matches('/');

    // Prevent cross-provider/arbitrary-host key exfiltration: only attach stored cloud keys
    // when targeting an official provider endpoint or the exact already-saved custom base URL.
    let api_key = if use_whisper {
        if prov != "openai" && prov != "openai_compatible" {
            return Err(
                "Whisper model discovery only supports OpenAI or OpenAI-compatible endpoints."
                    .into(),
            );
        }
        let saved_w = cfg.whisper_base_url.trim().trim_end_matches('/');
        let req_is_openai_default =
            req_base.is_empty() || req_base.eq_ignore_ascii_case("https://api.openai.com/v1");
        if kanalcast_core::seo::is_localhost_url(req_base) {
            None
        } else if (!saved_w.is_empty() && req_base.eq_ignore_ascii_case(saved_w))
            || (saved_w.is_empty() && req_is_openai_default)
        {
            let target_url = resolve_openai_models_url(req_base).map_err(map_err)?;
            SecretStore::whisper_api_key_for_endpoint(&cfg, &target_url)
        } else if saved_w.is_empty()
            && cfg.llm_provider.eq_ignore_ascii_case("openai_compatible")
            && !cfg.llm_base_url.trim().is_empty()
            && req_base.eq_ignore_ascii_case(cfg.llm_base_url.trim().trim_end_matches('/'))
        {
            // Only fall back to the active LLM key (never a dedicated WHISPER_API_KEY) when sharing LLM host.
            SecretStore::llm_api_key_for_provider(&cfg, &cfg.llm_provider)
        } else {
            return Err(
                "Save your Whisper Base URL and API key first before fetching models.".into(),
            );
        }
    } else if prov == "openai_compatible" {
        let saved_l = cfg.llm_base_url.trim().trim_end_matches('/');
        if cfg.llm_provider.eq_ignore_ascii_case("openai_compatible")
            && !saved_l.is_empty()
            && req_base.eq_ignore_ascii_case(saved_l)
        {
            SecretStore::llm_api_key_for_provider(&cfg, "openai_compatible")
        } else if kanalcast_core::seo::is_localhost_url(req_base) {
            None
        } else {
            return Err(
                "Save your OpenAI-Compatible provider and Base URL in Settings first before fetching models with your stored API key."
                    .into(),
            );
        }
    } else if cfg.llm_provider.eq_ignore_ascii_case(&prov) {
        SecretStore::llm_api_key_for_provider(&cfg, &prov)
    } else {
        return Err(format!(
            "Save provider '{prov}' and its API key in Settings first before fetching its model list."
        ));
    };

    fetch_available_models(&provider, base_url.as_deref(), api_key.as_deref())
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn get_whisper_status_cmd() -> Result<WhisperStatus, String> {
    tokio::task::spawn_blocking(|| {
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok(whisper_status(&cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn download_whisper_offline_cmd(
    app: tauri::AppHandle,
    model_id: String,
) -> Result<WhisperStatus, String> {
    let cfg = tokio::task::spawn_blocking({
        let model_id = model_id.clone();
        move || {
            let mut cfg = AppConfig::load().map_err(map_err)?;
            cfg.whisper_mode = "offline".to_string();
            cfg.whisper_offline_model = model_id;
            cfg.save().map_err(map_err)?;
            Ok::<AppConfig, String>(cfg)
        }
    })
    .await
    .map_err(map_err)??;

    download_offline_bundle(&cfg, &model_id, |progress| {
        let _ = app.emit("whisper-download-progress", progress);
    })
    .await
    .map_err(map_err)
}

#[tauri::command]
async fn delete_whisper_model_cmd(model_id: String) -> Result<WhisperStatus, String> {
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        delete_offline_model(&cfg, &model_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn get_vision_status_cmd() -> Result<VisionStatus, String> {
    tokio::task::spawn_blocking(|| {
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok(inspect_vision_status(&cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn download_vision_pack_cmd(
    app: tauri::AppHandle,
    subject_mode: Option<String>,
    model_tier: Option<String>,
) -> Result<VisionStatus, String> {
    let cfg = tokio::task::spawn_blocking(move || {
        let mut cfg = AppConfig::load().map_err(map_err)?;
        if let Some(m) = subject_mode {
            cfg.vision_subject_mode = normalize_subject_mode(&m).to_string();
        }
        if let Some(t) = model_tier {
            cfg.vision_model_tier = normalize_model_tier(&t).to_string();
        }
        cfg.save().map_err(map_err)?;
        Ok::<AppConfig, String>(cfg)
    })
    .await
    .map_err(map_err)??;

    let _ = download_vision_pack(&cfg.vision_subject_mode, &cfg.vision_model_tier, |progress| {
        let _ = app.emit("vision-download-progress", progress);
    })
    .await
    .map_err(map_err)?;

    Ok(inspect_vision_status(&cfg))
}

#[tauri::command]
async fn delete_vision_model_cmd(model_id: String) -> Result<VisionStatus, String> {
    tokio::task::spawn_blocking(move || {
        delete_vision_model(&model_id).map_err(map_err)?;
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok(inspect_vision_status(&cfg))
    })
    .await
    .map_err(map_err)?
}

#[derive(Debug, Serialize)]
pub struct LocalSrtLookup {
    pub path: String,
    pub srt: String,
    pub words: Vec<WordTimestamp>,
}

#[tauri::command]
async fn read_local_srt_if_exists_cmd(
    root_dir: String,
    video_path: Option<String>,
) -> Result<Option<LocalSrtLookup>, String> {
    tokio::task::spawn_blocking(move || {
        let mut candidates: Vec<PathBuf> = Vec::new();
        let root_trim = root_dir.trim();
        if !root_trim.is_empty() {
            let rp = Path::new(root_trim);
            if reject_unsafe_ipc_path(rp, "project root", false).is_ok() && !is_inside_data_dir(rp) {
                candidates.push(rp.join("kanalcast_exports").join("subtitles_whisper.srt"));
            }
        }
        if let Some(ref vp_str) = video_path {
            let vp = Path::new(vp_str.trim());
            if reject_unsafe_ipc_path(vp, "video", false).is_ok() && !is_inside_data_dir(vp) {
                if let Some(parent) = vp.parent() {
                    candidates.push(parent.join("kanalcast_exports").join("subtitles_whisper.srt"));
                    if let Some(stem) = vp.file_stem().and_then(|s| s.to_str()) {
                        candidates.push(parent.join(format!("{stem}.srt")));
                    }
                }
            }
        }
        for cand in candidates {
            let Ok(meta) = std::fs::symlink_metadata(&cand) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                continue;
            }
            if meta.len() > 2 * 1024 * 1024 {
                continue;
            }
            let Ok(canon) = std::fs::canonicalize(&cand) else {
                continue;
            };
            if is_inside_data_dir(&canon) {
                continue;
            }
            if let Ok(srt) = std::fs::read_to_string(&canon) {
                if srt.contains("-->") {
                    let words = load_words_sidecar(&canon).unwrap_or_default();
                    return Ok(Some(LocalSrtLookup {
                        path: canon.to_string_lossy().into_owned(),
                        srt,
                        words,
                    }));
                }
            }
        }
        Ok(None)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn read_text_file_cmd(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let p = Path::new(&path);
        let sym = std::fs::symlink_metadata(p).map_err(map_err)?;
        if sym.file_type().is_symlink() || !sym.file_type().is_file() {
            return Err("Refusing to read symlinks or non-files.".into());
        }
        let canon = std::fs::canonicalize(p).map_err(map_err)?;
        if is_inside_data_dir(&canon) {
            return Err("Refusing to read files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(&canon, &["txt", "srt", "md", "vtt"], "script")?;
        let meta = std::fs::metadata(&canon).map_err(map_err)?;
        if meta.len() > 512 * 1024 {
            return Err("Script file is too large (max 512 KB).".into());
        }
        std::fs::read_to_string(&canon).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn capture_thumbnail_cmd(
    app: tauri::AppHandle,
    video_path: String,
    output_path: String,
    timestamp_sec: f64,
) -> Result<String, String> {
    let in_p = PathBuf::from(&video_path);
    if is_inside_data_dir(&in_p) {
        return Err("Refusing to read media inside KanalCast config directory.".into());
    }
    let out_p = PathBuf::from(&output_path);
    if is_inside_data_dir(&out_p) {
        return Err("Refusing to write thumbnail inside KanalCast config directory.".into());
    }
    validate_allowed_extension(&out_p, &["jpg", "jpeg", "png", "webp"], "thumbnail")?;

    let saved = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        media
            .extract_thumbnail(&in_p, &out_p, timestamp_sec)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)??;

    allow_asset_if_media(&app, &saved);
    Ok(saved)
}

#[tauri::command]
async fn delete_project_cmd(
    db_state: tauri::State<'_, DbState>,
    project_id: String,
) -> Result<(), String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || db.delete_project(&project_id).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
async fn import_project_cmd(
    app: tauri::AppHandle,
    db_state: tauri::State<'_, DbState>,
    path: String,
) -> Result<ProjectImport, String> {
    let in_p = PathBuf::from(&path);
    if is_inside_data_dir(&in_p) {
        return Err("Refusing to import files from KanalCast config directory.".into());
    }
    let db = db_state.0.clone();
    let project = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let mut project = import_project(&in_p, &cfg).map_err(map_err)?;
        if let Ok(Some(existing)) = db.find_project_by_source(&project) {
            project.id = existing.id;
        }
        db.upsert_project(&project).map_err(map_err)?;
        Ok::<ProjectImport, String>(project)
    })
    .await
    .map_err(map_err)??;

    if let Some(ref p) = project.master_video_path {
        allow_asset_if_media(&app, p);
    }
    if let Some(ref p) = project.share_video_path {
        allow_asset_if_media(&app, p);
    }
    Ok(project)
}

#[tauri::command]
async fn list_projects_cmd(
    app: tauri::AppHandle,
    db_state: tauri::State<'_, DbState>,
) -> Result<Vec<ProjectImport>, String> {
    let db = db_state.0.clone();
    let list = tokio::task::spawn_blocking(move || db.list_projects().map_err(map_err))
        .await
        .map_err(map_err)??;
    for proj in &list {
        if let Some(ref p) = proj.master_video_path {
            allow_asset_if_media(&app, p);
        }
        if let Some(ref p) = proj.share_video_path {
            allow_asset_if_media(&app, p);
        }
    }
    Ok(list)
}

const MAX_WORKSPACE_JSON_BYTES: usize = 20 * 1024 * 1024;

fn authorize_workspace_media(app: &tauri::AppHandle, val: &serde_json::Value) {
    let try_allow = |opt_path: Option<&str>| {
        if let Some(raw) = opt_path {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let p = Path::new(trimmed);
                if reject_unsafe_ipc_path(p, "workspace media", true).is_ok() && p.is_file() {
                    allow_asset_if_media(app, trimmed);
                }
            }
        }
    };

    try_allow(val["project"]["master_video_path"].as_str());
    try_allow(val["project"]["share_video_path"].as_str());
    try_allow(val["yt_thumb_path"].as_str());
    if let Some(clips) = val["rendered_clips"].as_array() {
        for clip in clips {
            try_allow(clip["output_path"].as_str());
            try_allow(clip["thumbnail_path"].as_str());
        }
    }
}

#[tauri::command]
async fn save_studio_workspace_cmd(
    db_state: tauri::State<'_, DbState>,
    project_id: String,
    state_json: String,
) -> Result<(), String> {
    let clean_id = project_id.trim().to_string();
    if clean_id.is_empty() {
        return Err("Project ID cannot be empty.".into());
    }
    if state_json.len() > MAX_WORKSPACE_JSON_BYTES {
        return Err("Studio workspace snapshot exceeds 20 MB limit.".into());
    }
    let val: serde_json::Value = serde_json::from_str(&state_json)
        .map_err(|e| format!("Invalid studio workspace JSON: {e}"))?;
    if !val.is_object() {
        return Err("Studio workspace snapshot must be a JSON object.".into());
    }
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || {
        if let Ok(proj) = serde_json::from_value::<ProjectImport>(val["project"].clone()) {
            let _ = db.upsert_project(&proj);
        }
        db.upsert_studio_workspace(&clean_id, &state_json)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn load_studio_workspace_cmd(
    app: tauri::AppHandle,
    db_state: tauri::State<'_, DbState>,
    project_id: Option<String>,
) -> Result<Option<String>, String> {
    let db = db_state.0.clone();
    let json_opt = tokio::task::spawn_blocking(move || {
        if let Some(ref pid) = project_id {
            db.get_studio_workspace(pid.trim()).map_err(map_err)
        } else {
            db.get_latest_studio_workspace()
                .map(|opt| opt.map(|(_, j)| j))
                .map_err(map_err)
        }
    })
    .await
    .map_err(map_err)??;

    if let Some(ref raw) = json_opt {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) {
            authorize_workspace_media(&app, &val);
        }
    }
    Ok(json_opt)
}

#[tauri::command]
async fn save_project_file_cmd(output_path: String, state_json: String) -> Result<String, String> {
    if state_json.len() > MAX_WORKSPACE_JSON_BYTES {
        return Err("Project file exceeds 20 MB limit.".into());
    }
    let val: serde_json::Value = serde_json::from_str(&state_json)
        .map_err(|e| format!("Invalid project JSON: {e}"))?;
    if !val.is_object() {
        return Err("Project snapshot must be a JSON object.".into());
    }
    let pretty = serde_json::to_string_pretty(&val).map_err(map_err)?;
    tokio::task::spawn_blocking(move || {
        let p = Path::new(&output_path);
        reject_unsafe_ipc_path(p, "project file", true)?;
        if is_inside_data_dir(p) {
            return Err("Refusing to write files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(p, &["kanalcast"], "project file")?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(map_err)?;
        }
        std::fs::write(p, pretty).map_err(map_err)?;
        Ok(output_path)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn load_project_file_cmd(
    app: tauri::AppHandle,
    db_state: tauri::State<'_, DbState>,
    input_path: String,
) -> Result<String, String> {
    let db = db_state.0.clone();
    let (raw, val) = tokio::task::spawn_blocking(move || {
        let p = Path::new(&input_path);
        reject_unsafe_ipc_path(p, "project file", true)?;
        let sym = std::fs::symlink_metadata(p).map_err(map_err)?;
        if sym.file_type().is_symlink() || !sym.file_type().is_file() {
            return Err("Refusing to read symlinks or non-files.".into());
        }
        let canon = std::fs::canonicalize(p).map_err(map_err)?;
        if is_inside_data_dir(&canon) {
            return Err("Refusing to read files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(&canon, &["kanalcast"], "project file")?;
        let meta = std::fs::metadata(&canon).map_err(map_err)?;
        if meta.len() > MAX_WORKSPACE_JSON_BYTES as u64 {
            return Err("Project file exceeds 20 MB limit.".into());
        }
        let raw = std::fs::read_to_string(&canon).map_err(map_err)?;
        let val: serde_json::Value =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid .kanalcast file: {e}"))?;
        if !val.is_object() || val.get("project").is_none() || val["project"].is_null() {
            return Err("Invalid .kanalcast project file (missing 'project' object).".into());
        }
        if let Ok(proj) = serde_json::from_value::<ProjectImport>(val["project"].clone()) {
            db.upsert_project(&proj).map_err(map_err)?;
            db.upsert_studio_workspace(&proj.id, &raw).map_err(map_err)?;
        }
        Ok::<(String, serde_json::Value), String>((raw, val))
    })
    .await
    .map_err(map_err)??;

    authorize_workspace_media(&app, &val);
    Ok(raw)
}

#[tauri::command]
async fn detect_chapters_cmd(
    project: ProjectImport,
    srt_content: String,
) -> Result<Vec<ChapterMarker>, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    detect_chapters_from_srt(&project, &srt_content, &cfg)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn generate_seo_cmd(project: ProjectImport) -> Result<SeoPackage, String> {
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok(generate_seo_package(&project, &cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn enhance_seo_ai_cmd(
    project: ProjectImport,
    base: SeoPackage,
) -> Result<SeoPackage, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    enhance_seo_with_llm(&project, &base, &cfg)
        .await
        .map_err(map_err)
}

#[tauri::command]
fn lint_title_cmd(title: String) -> TitleScore {
    score_title(&title)
}

#[tauri::command]
async fn write_srt_file_cmd(output_path: String, srt_content: String) -> Result<String, String> {
    if srt_content.len() > 5 * 1024 * 1024 {
        return Err("SRT subtitle content exceeds 5 MB limit.".into());
    }
    tokio::task::spawn_blocking(move || {
        let p = Path::new(&output_path);
        reject_unsafe_ipc_path(p, "subtitle output", true)?;
        if is_inside_data_dir(p) {
            return Err("Refusing to write files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(p, &["srt", "vtt"], "subtitle")?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(map_err)?;
        }
        std::fs::write(p, srt_content).map_err(map_err)?;
        Ok(output_path)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn render_vertical_clip_cmd(
    app: tauri::AppHandle,
    input_path: String,
    output_path: String,
    preset: ClipPreset,
    srt_path: Option<String>,
) -> Result<ClipResult, String> {
    let in_p = PathBuf::from(&input_path);
    reject_unsafe_ipc_path(&in_p, "input media", true)?;
    if is_inside_data_dir(&in_p) {
        return Err("Refusing to read input media inside KanalCast config directory.".into());
    }
    if let Some(ref s) = srt_path {
        let sp = Path::new(s);
        if is_inside_data_dir(sp) {
            return Err("Refusing to read subtitle inside KanalCast config directory.".into());
        }
        validate_allowed_extension(sp, &["srt", "vtt"], "subtitle")?;
    }
    if let Some(ref bgm) = preset.bgm_path {
        if !bgm.trim().is_empty() {
            let bp = Path::new(bgm.trim());
            if is_inside_data_dir(bp) {
                return Err("Refusing to read BGM inside KanalCast config directory.".into());
            }
            validate_allowed_extension(bp, &["mp3", "wav", "m4a", "aac", "ogg", "flac"], "BGM audio")?;
        }
    }
    if let Some(ref wm) = preset.watermark_path {
        if !wm.trim().is_empty() {
            let wp = Path::new(wm.trim());
            if is_inside_data_dir(wp) {
                return Err("Refusing to read watermark inside KanalCast config directory.".into());
            }
            validate_allowed_extension(wp, &["png", "jpg", "jpeg", "webp"], "watermark image")?;
        }
    }
    let out_p = PathBuf::from(&output_path);
    reject_unsafe_ipc_path(&out_p, "clip output", true)?;
    if is_inside_data_dir(&out_p) {
        return Err("Refusing to render clip inside KanalCast config directory.".into());
    }
    validate_allowed_extension(&out_p, &["mp4", "mov", "mkv"], "video output")?;

    let app_emit = app.clone();
    let result = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let mut effective_preset = preset;
        if effective_preset.vision_subject_mode.is_none() {
            effective_preset.vision_subject_mode = Some(cfg.vision_subject_mode.clone());
        }
        if effective_preset.vision_model_tier.is_none() {
            effective_preset.vision_model_tier = Some(cfg.vision_model_tier.clone());
        }
        let media = MediaEngine::from_config(&cfg);
        media
            .render_vertical_clip_with_progress(
                &in_p,
                &out_p,
                &effective_preset,
                srt_path.as_deref().map(Path::new),
                None,
                |progress| {
                    let _ = app_emit.emit("clip-render-progress", progress);
                },
            )
            .map_err(map_err)
    })
    .await
    .map_err(map_err)??;

    allow_asset_if_media(&app, &result.output_path);
    if let Some(ref t) = result.thumbnail_path {
        allow_asset_if_media(&app, t);
    }
    Ok(result)
}

async fn scan_project_audio_peaks(project: &ProjectImport, cfg: &AppConfig) -> Vec<AudioPeak> {
    let video_path_opt = project
        .master_video_path
        .clone()
        .or_else(|| project.share_video_path.clone());
    if let Some(vp_str) = video_path_opt {
        let vp = PathBuf::from(&vp_str);
        if !is_inside_data_dir(&vp) && vp.is_file() {
            let cfg_clone = cfg.clone();
            return tokio::task::spawn_blocking(move || {
                let media = MediaEngine::from_config(&cfg_clone);
                media.detect_audio_peaks(&vp).unwrap_or_default()
            })
            .await
            .unwrap_or_default();
        }
    }
    Vec::new()
}

#[tauri::command]
async fn detect_ai_viral_clips_cmd(
    project: ProjectImport,
    srt_content: String,
) -> Result<Vec<ClipPreset>, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let peaks = scan_project_audio_peaks(&project, &cfg).await;
    detect_ai_viral_clips_with_peaks(&project, &srt_content, &peaks, &cfg)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn detect_ai_montages_cmd(
    project: ProjectImport,
    srt_content: String,
) -> Result<Vec<MontagePlan>, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let peaks = scan_project_audio_peaks(&project, &cfg).await;
    detect_ai_highlight_montages(&project, &srt_content, &peaks, &cfg)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn analyze_face_track_cmd(
    video_path: String,
    start_sec: f64,
    end_sec: f64,
    subject_mode: Option<String>,
    model_tier: Option<String>,
) -> Result<FaceTrackResult, String> {
    let vp = PathBuf::from(&video_path);
    if is_inside_data_dir(&vp) {
        return Err("Refusing to read media inside KanalCast config directory.".into());
    }
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        let opts = TrackOptions {
            subject_mode: subject_mode.unwrap_or_else(|| cfg.vision_subject_mode.clone()),
            model_tier: model_tier.unwrap_or_else(|| cfg.vision_model_tier.clone()),
        };
        media
            .analyze_face_track_with_options(&vp, start_sec, end_sec, &opts)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn validate_video_cmd(
    video_path: String,
    platform: Platform,
    is_short: Option<bool>,
) -> Result<Vec<String>, String> {
    let vp = PathBuf::from(&video_path);
    if is_inside_data_dir(&vp) {
        return Err("Refusing to inspect media inside KanalCast config directory.".into());
    }
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        let probe = media.probe(&vp).map_err(map_err)?;
        Ok(validate_for_platform_with_short(
            &probe,
            platform,
            is_short.unwrap_or(false),
        ))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn schedule_job_cmd(
    db_state: tauri::State<'_, DbState>,
    request: ScheduleRequest,
) -> Result<ScheduledJob, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    schedule_job(&db_state.0, &cfg, request)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn list_jobs_cmd(db_state: tauri::State<'_, DbState>) -> Result<Vec<ScheduledJob>, String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || db.list_jobs(None).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
async fn cancel_job_cmd(
    db_state: tauri::State<'_, DbState>,
    job_id: String,
) -> Result<ScheduledJob, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let mut job = db_state
        .0
        .get_job(&job_id)
        .map_err(map_err)?
        .ok_or_else(|| format!("Job '{job_id}' not found"))?;
    job.status = JobStatus::Cancelled;
    job.updated_at = Utc::now();

    if let Ok(r2) = R2Client::from_config(&cfg) {
        if let Some(key) = job.r2_object_key.take() {
            if validate_r2_media_key(&key).is_ok() {
                let _ = r2.delete_object(&key).await;
            }
            job.remote_video_url = None;
        }
    }
    db_state.0.upsert_job(&job).map_err(map_err)?;
    sync_queue_with_r2(&db_state.0, &cfg, &[])
        .await
        .map_err(map_err)?;
    Ok(job)
}

#[tauri::command]
async fn retry_job_cmd(
    db_state: tauri::State<'_, DbState>,
    job_id: String,
) -> Result<ScheduledJob, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    retry_job(&db_state.0, &cfg, &job_id).await.map_err(map_err)
}

#[tauri::command]
async fn delete_job_cmd(
    db_state: tauri::State<'_, DbState>,
    job_id: String,
) -> Result<(), String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    if let Some(job) = db_state.0.get_job(&job_id).map_err(map_err)? {
        if let Some(key) = job.r2_object_key {
            if validate_r2_media_key(&key).is_ok() {
                if let Ok(r2) = R2Client::from_config(&cfg) {
                    let _ = r2.delete_object(&key).await;
                }
            }
        }
    }
    db_state.0.delete_job(&job_id).map_err(map_err)?;
    sync_queue_with_r2(&db_state.0, &cfg, &[job_id.as_str()])
        .await
        .map_err(map_err)?;
    Ok(())
}

#[tauri::command]
async fn run_queue_now_cmd(
    db_state: tauri::State<'_, DbState>,
) -> Result<QueueRunSummary, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    run_due_queue(Some(&db_state.0), &cfg, false)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn sync_analytics_cmd(
    db_state: tauri::State<'_, DbState>,
) -> Result<AnalyticsSyncSummary, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    // Also merge CI-synced metrics from R2 if configured
    if let Ok(r2) = R2Client::from_config(&cfg) {
        if let Ok(remote_snaps) = r2.pull_analytics().await {
            for snap in remote_snaps {
                let _ = db_state.0.upsert_metric(&snap);
            }
        }
    }
    sync_all_analytics(Some(&db_state.0), &cfg, true)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn reschedule_job_cmd(
    db_state: tauri::State<'_, DbState>,
    job_id: String,
    scheduled_for: String,
) -> Result<ScheduledJob, String> {
    let dt = DateTime::parse_from_rfc3339(&scheduled_for)
        .map_err(map_err)?
        .with_timezone(&Utc);
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    reschedule_job(&db_state.0, &cfg, &job_id, dt)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn fetch_trend_radar_cmd(
    db_state: tauri::State<'_, DbState>,
    region_code: Option<String>,
    category_id: Option<String>,
    max_results: Option<usize>,
) -> Result<TrendRadarReport, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let region = region_code
        .filter(|r| !r.trim().is_empty())
        .unwrap_or_else(|| cfg.trend_default_region.clone());
    let report = fetch_trend_radar(&cfg, &region, category_id.as_deref(), max_results.unwrap_or(30))
        .await
        .map_err(map_err)?;

    if !report.videos.is_empty() {
        let pulse = YoutubeTrendingPulse {
            region_code: report.region_code.clone(),
            fetched_at: report.fetched_at,
            samples: report
                .videos
                .iter()
                .map(|v| YoutubeTrendingSample {
                    published_at: v.published_at,
                    views_per_hour: v.views_per_hour,
                })
                .collect(),
        };
        if let Ok(json) = serde_json::to_string(&pulse) {
            let _ = db_state
                .0
                .upsert_insight_cache("youtube_trending_pulse", &json);
        }
    }

    Ok(report)
}

#[tauri::command]
async fn analyze_trends_ai_cmd(report: TrendRadarReport) -> Result<String, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    analyze_trends_with_ai(&report, &cfg).await.map_err(map_err)
}

#[tauri::command]
async fn list_templates_cmd(
    db_state: tauri::State<'_, DbState>,
) -> Result<Vec<ContentTemplate>, String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || db.list_templates().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
async fn save_template_cmd(
    db_state: tauri::State<'_, DbState>,
    template: ContentTemplate,
) -> Result<ContentTemplate, String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || {
        db.upsert_template(&template).map_err(map_err)?;
        Ok(template)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
async fn delete_template_cmd(
    db_state: tauri::State<'_, DbState>,
    template_id: String,
) -> Result<(), String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || db.delete_template(&template_id).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
async fn get_algorithm_report_cmd(
    db_state: tauri::State<'_, DbState>,
) -> Result<AlgorithmReport, String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let snaps = db.latest_metrics(None).map_err(map_err)?;
        let (ig_online, ig_updated) = match db.get_insight_cache("instagram_online_followers") {
            Ok(Some((json, dt))) => (serde_json::from_str::<Vec<u64>>(&json).ok(), Some(dt)),
            _ => (None, None),
        };
        let yt_pulse = match db.get_insight_cache("youtube_trending_pulse") {
            Ok(Some((json, _dt))) => serde_json::from_str::<YoutubeTrendingPulse>(&json).ok(),
            _ => None,
        };
        Ok(build_algorithm_report_with_realtime(
            &snaps,
            &cfg.timezone,
            ig_online,
            ig_updated,
            yt_pulse.as_ref(),
        ))
    })
    .await
    .map_err(map_err)?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let db = Database::open(&db_path()?)?;
            app.manage(DbState(Arc::new(db)));
            Ok(())
        })
        .manage(OAuthCancelState(Mutex::new(None)))
        .manage(ManualOAuthState(Mutex::new(None)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            allow_media_preview_cmd,
            get_system_status,
            save_app_config,
            save_secret_cmd,
            reveal_secret_cmd,
            oauth_login_localhost_cmd,
            oauth_cancel_localhost_cmd,
            oauth_start_manual_cmd,
            oauth_cancel_manual_cmd,
            oauth_complete_manual_cmd,
            discover_meta_ids_cmd,
            oauth_refresh_threads_cmd,
            test_llm_cmd,
            fetch_llm_models_cmd,
            get_whisper_status_cmd,
            download_whisper_offline_cmd,
            delete_whisper_model_cmd,
            get_vision_status_cmd,
            download_vision_pack_cmd,
            delete_vision_model_cmd,
            read_local_srt_if_exists_cmd,
            read_text_file_cmd,
            transcribe_video_srt_cmd,
            transcribe_video_detailed_cmd,
            detect_encoders_cmd,
            detect_audio_peaks_cmd,
            reveal_in_folder_cmd,
            capture_thumbnail_cmd,
            import_project_cmd,
            list_projects_cmd,
            delete_project_cmd,
            save_studio_workspace_cmd,
            load_studio_workspace_cmd,
            save_project_file_cmd,
            load_project_file_cmd,
            detect_chapters_cmd,
            generate_seo_cmd,
            enhance_seo_ai_cmd,
            detect_ai_viral_clips_cmd,
            detect_ai_montages_cmd,
            analyze_face_track_cmd,
            lint_title_cmd,
            write_srt_file_cmd,
            render_vertical_clip_cmd,
            validate_video_cmd,
            schedule_job_cmd,
            list_jobs_cmd,
            cancel_job_cmd,
            retry_job_cmd,
            reschedule_job_cmd,
            delete_job_cmd,
            run_queue_now_cmd,
            sync_analytics_cmd,
            get_algorithm_report_cmd,
            fetch_trend_radar_cmd,
            analyze_trends_ai_cmd,
            list_templates_cmd,
            save_template_cmd,
            delete_template_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("error while running KanalCast desktop application");
}
