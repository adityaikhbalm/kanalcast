mod backup;
mod dpapi;
mod secrets;

pub use backup::{export_workspace_backup, import_workspace_backup, import_workspace_backup_with_db};
pub(crate) use dpapi::{open_local_text, seal_local_text};
pub use secrets::{url_origin_key, SecretKey, SecretStore};
pub use zeroize::Zeroizing;

use crate::error::{KanalCastError, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn default_ui_language() -> String {
    "id".to_string()
}

fn default_whisper_mode() -> String {
    "offline".to_string()
}

fn default_whisper_offline_model() -> String {
    "large-v3-turbo-q5_0".to_string()
}

fn default_trend_region() -> String {
    "ID".to_string()
}

fn default_auto_update_enabled() -> bool {
    true
}

fn default_vision_subject_mode() -> String {
    "auto".to_string()
}

fn default_vision_model_tier() -> String {
    "light".to_string()
}

fn default_auto_whisper_on_import() -> bool {
    true
}

/// Non-secret user preferences stored in `%APPDATA%/kanalcast/config.toml` (or XDG config dir).
/// Secrets (client secrets, access/refresh tokens, R2 keys, LLM keys) are NEVER written here.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub ffmpeg_bin: String,
    pub ffprobe_bin: String,
    pub timezone: String,
    pub default_language: String,
    #[serde(default = "default_ui_language")]
    pub ui_language: String,
    pub youtube_default_category_id: String,
    /// When true, YouTube uploads default to `private` with a reminder until Google API Audit passes.
    pub youtube_audit_locked_private: bool,
    /// When true, account has unlocked YouTube Advanced Features (enables Related Video Studio quick link for Shorts).
    #[serde(default)]
    pub youtube_advanced_features_enabled: bool,
    /// Default ISO-3166 region code for live Trend Radar queries (e.g. "ID", "US").
    #[serde(default = "default_trend_region")]
    pub trend_default_region: String,
    /// "UPLOAD" (Inbox draft) until TikTok app passes audit; "DIRECT_POST" afterward.
    pub tiktok_post_mode: String,
    pub r2_account_id: String,
    pub r2_bucket: String,
    pub meta_page_id: String,
    pub meta_ig_user_id: String,
    #[serde(default)]
    pub threads_user_id: String,
    pub tiktok_open_id: String,
    #[serde(default)]
    pub oauth_https_redirect_uri: String,
    pub llm_provider: String,
    pub llm_model: String,
    #[serde(default)]
    pub llm_base_url: String,
    /// "offline" (local whisper.cpp) | "online" (Groq / OpenAI / custom /audio/transcriptions).
    #[serde(default = "default_whisper_mode")]
    pub whisper_mode: String,
    #[serde(default)]
    pub whisper_base_url: String,
    #[serde(default)]
    pub whisper_model: String,
    #[serde(default = "default_whisper_offline_model")]
    pub whisper_offline_model: String,
    #[serde(default)]
    pub brand_youtube_footer: String,
    #[serde(default)]
    pub brand_default_tags: String,
    #[serde(default)]
    pub brand_short_cta: String,
    #[serde(default)]
    pub brand_ai_instructions: String,
    /// Auto-detected from Google OAuth response ("production" when refresh_token_expires_in is absent, else "testing").
    #[serde(default)]
    pub youtube_token_mode: String,
    #[serde(default)]
    pub youtube_token_expires_at: Option<String>,
    #[serde(default)]
    pub meta_token_expires_at: Option<String>,
    #[serde(default)]
    pub threads_token_expires_at: Option<String>,
    #[serde(default)]
    pub tiktok_token_expires_at: Option<String>,
    /// When true, KanalCast checks GitHub Releases for cryptographically signed updates on startup.
    #[serde(default = "default_auto_update_enabled")]
    pub auto_update_enabled: bool,
    /// Subject mode for ONNX Auto-Track: `"auto"` | `"human_animal"` | `"anime_character"`.
    #[serde(default = "default_vision_subject_mode")]
    pub vision_subject_mode: String,
    /// Model accuracy/size tier for ONNX Auto-Track: `"light"` | `"medium"` | `"heavy"`.
    #[serde(default = "default_vision_model_tier")]
    pub vision_model_tier: String,
    /// When true, importing a video in Studio automatically runs Whisper if no .SRT exists yet.
    #[serde(default = "default_auto_whisper_on_import")]
    pub auto_whisper_on_import: bool,
    /// Optional SSRF-safe webhook URL (Discord, Slack, or Telegram Bot API) alerted when a scheduled publish fails or needs review.
    #[serde(default)]
    pub alert_webhook_url: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ffmpeg_bin: detect_default_binary("ffmpeg"),
            ffprobe_bin: detect_default_binary("ffprobe"),
            timezone: "Asia/Jakarta".to_string(),
            default_language: "id".to_string(),
            ui_language: default_ui_language(),
            youtube_default_category_id: "27".to_string(),
            youtube_audit_locked_private: false,
            youtube_advanced_features_enabled: false,
            trend_default_region: default_trend_region(),
            tiktok_post_mode: "UPLOAD".to_string(),
            r2_account_id: String::new(),
            r2_bucket: "kanalcast-staging".to_string(),
            meta_page_id: String::new(),
            meta_ig_user_id: String::new(),
            threads_user_id: String::new(),
            tiktok_open_id: String::new(),
            oauth_https_redirect_uri: String::new(),
            llm_provider: "gemini".to_string(),
            llm_model: "gemini-2.5-flash".to_string(),
            llm_base_url: String::new(),
            whisper_mode: default_whisper_mode(),
            whisper_base_url: String::new(),
            whisper_model: String::new(),
            whisper_offline_model: default_whisper_offline_model(),
            brand_youtube_footer: String::new(),
            brand_default_tags: String::new(),
            brand_short_cta: String::new(),
            brand_ai_instructions: String::new(),
            youtube_token_mode: String::new(),
            youtube_token_expires_at: None,
            meta_token_expires_at: None,
            threads_token_expires_at: None,
            tiktok_token_expires_at: None,
            auto_update_enabled: default_auto_update_enabled(),
            vision_subject_mode: default_vision_subject_mode(),
            vision_model_tier: default_vision_model_tier(),
            auto_whisper_on_import: default_auto_whisper_on_import(),
            alert_webhook_url: String::new(),
        }
    }
}

pub(super) fn detect_default_binary(name: &str) -> String {
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join(&exe_name).is_file() {
                return name.to_string();
            }
        }
    }
    if let Ok(dir) = data_dir() {
        let managed = dir.join("bin").join(&exe_name);
        if managed.is_file() {
            return managed.to_string_lossy().into_owned();
        }
    }
    name.to_string()
}

/// Validates optional publish-failure alert webhook URL against an explicit exact-host and
/// path-prefix allowlist for Discord, Slack, and Telegram HTTPS endpoints (anti-SSRF).
pub fn validate_alert_webhook_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| KanalCastError::Validation("Invalid alert webhook URL: malformed URL.".into()))?;
    if parsed.scheme() != "https" {
        return Err(KanalCastError::Validation(
            "Rejected alert webhook URL: only https:// URLs are allowed.".into(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(KanalCastError::Validation(
            "Rejected alert webhook URL: credentials in URL are not allowed.".into(),
        ));
    }
    if parsed.fragment().is_some() {
        return Err(KanalCastError::Validation(
            "Rejected alert webhook URL: URL fragments (#) are not allowed.".into(),
        ));
    }
    let host = parsed
        .host_str()
        .map(|h| h.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let path = parsed.path();
    match host.as_str() {
        "discord.com" | "discordapp.com" => {
            if !path.starts_with("/api/webhooks/") || path.len() <= "/api/webhooks/".len() {
                return Err(KanalCastError::Validation(
                    "Discord alert webhook URL must use path '/api/webhooks/<id>/<token>'.".into(),
                ));
            }
        }
        "hooks.slack.com" => {
            if !path.starts_with("/services/") || path.len() <= "/services/".len() {
                return Err(KanalCastError::Validation(
                    "Slack alert webhook URL must use path '/services/...'.".into(),
                ));
            }
        }
        "api.telegram.org" => {
            if !path.starts_with("/bot") || !path.ends_with("/sendMessage") {
                return Err(KanalCastError::Validation(
                    "Telegram alert webhook URL must be 'https://api.telegram.org/bot<TOKEN>/sendMessage?chat_id=<ID>'."
                        .into(),
                ));
            }
            let has_chat_id = parsed
                .query_pairs()
                .any(|(k, v)| k == "chat_id" && !v.trim().is_empty());
            if !has_chat_id {
                return Err(KanalCastError::Validation(
                    "Telegram alert webhook URL must include a non-empty '?chat_id=<ID>' query parameter."
                        .into(),
                ));
            }
        }
        _ => {
            return Err(KanalCastError::Validation(format!(
                "Rejected alert webhook URL: unsupported host '{host}'. Allowed: discord.com, discordapp.com, hooks.slack.com, api.telegram.org."
            )));
        }
    }
    Ok(parsed.to_string())
}

pub(super) fn validate_config_binary_field(bin: &str, expected_stem: &str, strict_backup: bool) -> Result<()> {
    let trimmed = bin.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return Err(KanalCastError::Validation(format!(
            "{expected_stem} binary path cannot be empty."
        )));
    }
    let normalized = trimmed.replace('/', "\\");
    if normalized.starts_with(r"\\") {
        return Err(KanalCastError::Validation(format!(
            "Network UNC paths are not allowed for '{expected_stem}'."
        )));
    }
    let path = Path::new(trimmed);
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
        || normalized.split('\\').any(|seg| seg == "..")
    {
        return Err(KanalCastError::Validation(format!(
            "Parent traversal ('..') is not allowed for '{expected_stem}'."
        )));
    }
    let bytes = trimmed.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b':' {
            let is_drive = idx == 1
                && bytes[0].is_ascii_alphabetic()
                && matches!(bytes.get(2), Some(b'\\') | Some(b'/') | None);
            if !is_drive {
                return Err(KanalCastError::Validation(format!(
                    "Invalid colon/ADS syntax in '{expected_stem}' binary path."
                )));
            }
        }
    }
    let file_name = trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let expected_exe = format!("{expected_stem}.exe");
    if file_name != expected_stem && file_name != expected_exe {
        return Err(KanalCastError::Validation(format!(
            "Binary filename must be '{expected_stem}' or '{expected_exe}' (got '{file_name}')."
        )));
    }
    if strict_backup && (trimmed.contains('\\') || trimmed.contains('/')) {
        // Backup files may come from another machine or untrusted source: only allow bare
        // binary names on PATH or binaries directly inside KanalCast's managed `<data_dir>/bin/`.
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return Err(KanalCastError::Validation(format!(
                    "Backup config contains a symlink for '{expected_stem}', which is not permitted."
                )));
            }
        }
        let managed_ok = data_dir()
            .ok()
            .and_then(|d| {
                let managed = d.join("bin");
                let candidate_parent = path.parent()?;
                let norm_m = managed
                    .to_string_lossy()
                    .replace('/', "\\")
                    .trim_end_matches('\\')
                    .to_ascii_lowercase();
                let norm_p = candidate_parent
                    .to_string_lossy()
                    .replace('/', "\\")
                    .trim_end_matches('\\')
                    .to_ascii_lowercase();
                Some(norm_p == norm_m)
            })
            .unwrap_or(false);
        if !managed_ok {
            return Err(KanalCastError::Validation(format!(
                "Backup config contains an untrusted custom '{expected_stem}' path; only PATH or managed bin paths are permitted."
            )));
        }
    }
    Ok(())
}

/// Validates security-sensitive fields of `AppConfig` (binary names, outbound API URLs,
/// OAuth HTTPS redirect URI, alert webhook URL, and R2 identifiers).
pub fn validate_app_config_security(cfg: &AppConfig, strict_backup: bool) -> Result<()> {
    validate_config_binary_field(&cfg.ffmpeg_bin, "ffmpeg", strict_backup)?;
    validate_config_binary_field(&cfg.ffprobe_bin, "ffprobe", strict_backup)?;
    if !cfg.llm_base_url.trim().is_empty() {
        crate::http::validate_outbound_api_base_url(&cfg.llm_base_url, "AI Base URL")?;
    }
    if !cfg.whisper_base_url.trim().is_empty() {
        crate::http::validate_outbound_api_base_url(&cfg.whisper_base_url, "Whisper Base URL")?;
    }
    if !cfg.oauth_https_redirect_uri.trim().is_empty() {
        crate::http::validate_https_redirect_uri(&cfg.oauth_https_redirect_uri)?;
    }
    if !cfg.alert_webhook_url.trim().is_empty() {
        validate_alert_webhook_url(&cfg.alert_webhook_url)?;
    }
    if !cfg.r2_account_id.trim().is_empty() {
        crate::http::validate_r2_account_id(&cfg.r2_account_id)?;
    }
    if !cfg.r2_bucket.trim().is_empty() {
        crate::http::validate_r2_bucket(&cfg.r2_bucket)?;
    }
    Ok(())
}


pub(super) fn config_rmw_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

pub(super) fn vault_rmw_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

/// Atomically renames `tmp_path` onto `dest_path` without ever deleting `dest_path` first.
/// On Windows, retries briefly on transient sharing/Defender locks (`PermissionDenied`).
pub fn atomic_rename_with_retry(tmp_path: &Path, dest_path: &Path) -> Result<()> {
    let backoffs_ms: &[u64] = &[15, 30, 60, 120, 200];
    let mut last_err: Option<std::io::Error> = None;
    for attempt in 0..=backoffs_ms.len() {
        match std::fs::rename(tmp_path, dest_path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                let retryable = cfg!(windows)
                    && (e.kind() == std::io::ErrorKind::PermissionDenied
                        || matches!(e.raw_os_error(), Some(5) | Some(32) | Some(33)));
                last_err = Some(e);
                if retryable && attempt < backoffs_ms.len() {
                    std::thread::sleep(std::time::Duration::from_millis(backoffs_ms[attempt]));
                    continue;
                }
                break;
            }
        }
    }
    Err(last_err
        .unwrap_or_else(|| std::io::Error::other("atomic rename failed"))
        .into())
}

pub fn atomic_write_file(
    path: &Path,
    content: &[u8],
    restrict_unix_0600: bool,
) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tmp");
    let tmp_path = path.with_file_name(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    let mut tmp_guard = crate::path_safety::TempFileGuard::new(tmp_path.clone());

    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        if restrict_unix_0600 {
            opts.mode(0o600);
        }
        opts.open(&tmp_path)?
    };
    #[cfg(not(unix))]
    let mut file = {
        let _ = restrict_unix_0600;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?
    };

    file.write_all(content)?;
    file.sync_all()?;
    drop(file);

    atomic_rename_with_retry(&tmp_path, path)?;
    tmp_guard.disarm();
    Ok(())
}

pub fn data_dir() -> Result<PathBuf> {
    if let Ok(custom) = std::env::var("KANALCAST_DATA_DIR") {
        let path = PathBuf::from(custom);
        std::fs::create_dir_all(&path)?;
        return Ok(path);
    }
    let base = dirs::config_dir()
        .or_else(dirs::data_local_dir)
        .ok_or_else(|| KanalCastError::Config("Could not resolve OS config directory".into()))?;
    let dir = base.join("kanalcast");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn config_path() -> Result<PathBuf> {
    Ok(data_dir()?.join("config.toml"))
}

pub fn db_path() -> Result<PathBuf> {
    Ok(data_dir()?.join("kanalcast.db"))
}

pub(super) fn prefer_env_overrides() -> bool {
    let is_truthy = |name: &str| {
        std::env::var(name)
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false)
    };
    is_truthy("GITHUB_ACTIONS") || is_truthy("CI") || is_truthy("KANALCAST_PREFER_ENV")
}

impl AppConfig {
    pub fn load() -> Result<Self> {
        let path = config_path()?;
        Self::load_from_path(&path, prefer_env_overrides())
    }

    fn load_from_path(path: &Path, prefer_env: bool) -> Result<Self> {
        let existed = path.exists();
        let mut cfg = if existed {
            let raw = std::fs::read_to_string(path)?;
            toml::from_str(&raw)
                .map_err(|e| KanalCastError::Config(format!("Invalid config.toml: {e}")))?
        } else {
            Self::default()
        };
        // Only apply ambient OS env overrides when no config.toml exists yet (first run) or
        // explicitly in CI/headless automation. Otherwise a global machine env var like
        // `LLM_PROVIDER=openai` silently clobbers settings saved in the desktop GUI.
        if !existed || prefer_env {
            cfg.apply_env_overrides();
        }
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        let _guard = config_rmw_lock()
            .lock()
            .map_err(|_| KanalCastError::Config("Config lock was poisoned.".into()))?;
        let path = config_path()?;
        let body = toml::to_string_pretty(self)
            .map_err(|e| KanalCastError::Config(format!("Failed to serialize config: {e}")))?;
        atomic_write_file(&path, body.as_bytes(), false)
    }

    /// Atomically reloads the latest `config.toml`, applies `mutate`, and persists under a
    /// process-wide lock so concurrent OAuth completions or settings saves never clobber edits.
    pub fn update<F>(mutate: F) -> Result<Self>
    where
        F: FnOnce(&mut Self),
    {
        let _guard = config_rmw_lock()
            .lock()
            .map_err(|_| KanalCastError::Config("Config lock was poisoned.".into()))?;
        let path = config_path()?;
        let mut cfg = Self::load_from_path(&path, prefer_env_overrides())?;
        mutate(&mut cfg);
        let body = toml::to_string_pretty(&cfg)
            .map_err(|e| KanalCastError::Config(format!("Failed to serialize config: {e}")))?;
        atomic_write_file(&path, body.as_bytes(), false)?;
        Ok(cfg)
    }

    pub fn apply_env_overrides(&mut self) {
        let set_if = |var: &str, target: &mut String| {
            if let Ok(val) = std::env::var(var) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    *target = trimmed.to_string();
                }
            }
        };
        set_if("KANALCAST_FFMPEG_BIN", &mut self.ffmpeg_bin);
        set_if("KANALCAST_FFPROBE_BIN", &mut self.ffprobe_bin);
        set_if("KANALCAST_TIMEZONE", &mut self.timezone);
        set_if("KANALCAST_UI_LANGUAGE", &mut self.ui_language);
        set_if("YOUTUBE_DEFAULT_LANGUAGE", &mut self.default_language);
        set_if(
            "YOUTUBE_DEFAULT_CATEGORY_ID",
            &mut self.youtube_default_category_id,
        );
        set_if("TIKTOK_POST_MODE", &mut self.tiktok_post_mode);
        set_if("R2_ACCOUNT_ID", &mut self.r2_account_id);
        set_if("R2_BUCKET", &mut self.r2_bucket);
        set_if("META_PAGE_ID", &mut self.meta_page_id);
        set_if("META_IG_USER_ID", &mut self.meta_ig_user_id);
        set_if("THREADS_USER_ID", &mut self.threads_user_id);
        set_if("TIKTOK_OPEN_ID", &mut self.tiktok_open_id);
        set_if(
            "KANALCAST_OAUTH_HTTPS_REDIRECT_URI",
            &mut self.oauth_https_redirect_uri,
        );
        set_if("LLM_PROVIDER", &mut self.llm_provider);
        set_if("LLM_BASE_URL", &mut self.llm_base_url);
        set_if("WHISPER_MODE", &mut self.whisper_mode);
        set_if("WHISPER_BASE_URL", &mut self.whisper_base_url);
        set_if("LLM_WHISPER_MODEL", &mut self.whisper_model);
        set_if("WHISPER_MODEL", &mut self.whisper_model);
        set_if("WHISPER_OFFLINE_MODEL", &mut self.whisper_offline_model);
        if std::env::var("LLM_MODEL").ok().map(|s| s.trim().is_empty()).unwrap_or(true) {
            if self.llm_provider.eq_ignore_ascii_case("openai") && self.llm_model.starts_with("gemini") {
                self.llm_model = "gpt-4o-mini".to_string();
            } else if self.llm_provider.eq_ignore_ascii_case("anthropic") && self.llm_model.starts_with("gemini") {
                self.llm_model = "claude-3-5-sonnet-latest".to_string();
            }
        }
        set_if("LLM_MODEL", &mut self.llm_model);
        set_if("ALERT_WEBHOOK_URL", &mut self.alert_webhook_url);
        if let Ok(val) = std::env::var("YOUTUBE_AUDIT_LOCKED_PRIVATE") {
            self.youtube_audit_locked_private =
                matches!(val.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes");
        }
    }
}


#[cfg(test)]
mod tests;
