use crate::error::{KanalCastError, Result};
use crate::models::PlatformCredentialStatus;
use crate::seo::is_localhost_url;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[cfg(target_os = "windows")]
const KEYRING_SERVICE: &str = "kanalcast";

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

/// Non-secret user preferences stored in `%APPDATA%/kanalcast/config.toml` (or XDG config dir).
/// Secrets (client secrets, access/refresh tokens, R2 keys, LLM keys) are NEVER written here.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
        }
    }
}

fn detect_default_binary(name: &str) -> String {
    if let Ok(path_var) = std::env::var("PATH") {
        let exe_name = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        };
        for dir in std::env::split_paths(&path_var) {
            if dir.join(&exe_name).is_file() {
                return name.to_string();
            }
        }
    }
    name.to_string()
}

fn atomic_write_file(path: &Path, content: &[u8], restrict_unix_0600: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tmp");
    let tmp_path = path.with_file_name(format!(".{file_name}.{}.tmp", Uuid::new_v4()));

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

    if let Err(e) = file.write_all(content).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    drop(file);

    #[cfg(windows)]
    if path.exists() {
        // On Windows `std::fs::rename` fails if destination exists on older filesystems/locks;
        // try direct rename first, then fallback to remove + rename.
        if std::fs::rename(&tmp_path, path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(path);
    }

    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    Ok(())
}

/// Secret keys managed strictly via OS Credential Manager (Windows), local restricted vault,
/// or CI Environment Variables (GitHub Actions Secrets). Never written to git.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretKey {
    YoutubeClientId,
    YoutubeClientSecret,
    YoutubeRefreshToken,
    MetaAppId,
    MetaAppSecret,
    MetaAccessToken,
    ThreadsAppId,
    ThreadsAppSecret,
    ThreadsAccessToken,
    TiktokClientKey,
    TiktokClientSecret,
    TiktokRefreshToken,
    R2AccessKeyId,
    R2SecretAccessKey,
    QueueEncryptionKey,
    LlmApiKey,
    WhisperApiKey,
}

impl SecretKey {
    pub const ALL: &'static [SecretKey] = &[
        SecretKey::YoutubeClientId,
        SecretKey::YoutubeClientSecret,
        SecretKey::YoutubeRefreshToken,
        SecretKey::MetaAppId,
        SecretKey::MetaAppSecret,
        SecretKey::MetaAccessToken,
        SecretKey::ThreadsAppId,
        SecretKey::ThreadsAppSecret,
        SecretKey::ThreadsAccessToken,
        SecretKey::TiktokClientKey,
        SecretKey::TiktokClientSecret,
        SecretKey::TiktokRefreshToken,
        SecretKey::R2AccessKeyId,
        SecretKey::R2SecretAccessKey,
        SecretKey::QueueEncryptionKey,
        SecretKey::LlmApiKey,
        SecretKey::WhisperApiKey,
    ];

    pub fn env_name(&self) -> &'static str {
        match self {
            SecretKey::YoutubeClientId => "YOUTUBE_CLIENT_ID",
            SecretKey::YoutubeClientSecret => "YOUTUBE_CLIENT_SECRET",
            SecretKey::YoutubeRefreshToken => "YOUTUBE_REFRESH_TOKEN",
            SecretKey::MetaAppId => "META_APP_ID",
            SecretKey::MetaAppSecret => "META_APP_SECRET",
            SecretKey::MetaAccessToken => "META_ACCESS_TOKEN",
            SecretKey::ThreadsAppId => "THREADS_APP_ID",
            SecretKey::ThreadsAppSecret => "THREADS_APP_SECRET",
            SecretKey::ThreadsAccessToken => "THREADS_ACCESS_TOKEN",
            SecretKey::TiktokClientKey => "TIKTOK_CLIENT_KEY",
            SecretKey::TiktokClientSecret => "TIKTOK_CLIENT_SECRET",
            SecretKey::TiktokRefreshToken => "TIKTOK_REFRESH_TOKEN",
            SecretKey::R2AccessKeyId => "R2_ACCESS_KEY_ID",
            SecretKey::R2SecretAccessKey => "R2_SECRET_ACCESS_KEY",
            SecretKey::QueueEncryptionKey => "KANALCAST_QUEUE_KEY",
            SecretKey::LlmApiKey => "LLM_API_KEY",
            SecretKey::WhisperApiKey => "WHISPER_API_KEY",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_uppercase().as_str() {
            "YOUTUBE_CLIENT_ID" => Some(Self::YoutubeClientId),
            "YOUTUBE_CLIENT_SECRET" => Some(Self::YoutubeClientSecret),
            "YOUTUBE_REFRESH_TOKEN" => Some(Self::YoutubeRefreshToken),
            "META_APP_ID" => Some(Self::MetaAppId),
            "META_APP_SECRET" => Some(Self::MetaAppSecret),
            "META_ACCESS_TOKEN" => Some(Self::MetaAccessToken),
            "THREADS_APP_ID" => Some(Self::ThreadsAppId),
            "THREADS_APP_SECRET" => Some(Self::ThreadsAppSecret),
            "THREADS_ACCESS_TOKEN" => Some(Self::ThreadsAccessToken),
            "TIKTOK_CLIENT_KEY" => Some(Self::TiktokClientKey),
            "TIKTOK_CLIENT_SECRET" => Some(Self::TiktokClientSecret),
            "TIKTOK_REFRESH_TOKEN" => Some(Self::TiktokRefreshToken),
            "R2_ACCESS_KEY_ID" => Some(Self::R2AccessKeyId),
            "R2_SECRET_ACCESS_KEY" => Some(Self::R2SecretAccessKey),
            "KANALCAST_QUEUE_KEY" => Some(Self::QueueEncryptionKey),
            "LLM_API_KEY" => Some(Self::LlmApiKey),
            "WHISPER_API_KEY" => Some(Self::WhisperApiKey),
            _ => None,
        }
    }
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

impl AppConfig {
    pub fn load() -> Result<Self> {
        let path = config_path()?;
        let mut cfg = if path.exists() {
            let raw = std::fs::read_to_string(&path)?;
            toml::from_str(&raw)
                .map_err(|e| KanalCastError::Config(format!("Invalid config.toml: {e}")))?
        } else {
            Self::default()
        };
        cfg.apply_env_overrides();
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path()?;
        let body = toml::to_string_pretty(self)
            .map_err(|e| KanalCastError::Config(format!("Failed to serialize config: {e}")))?;
        atomic_write_file(&path, body.as_bytes(), false)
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
        if let Ok(val) = std::env::var("YOUTUBE_AUDIT_LOCKED_PRIVATE") {
            self.youtube_audit_locked_private =
                matches!(val.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes");
        }
    }
}

pub struct SecretStore;

impl SecretStore {
    /// Lookup order:
    /// 1. Environment variable (GitHub Actions Secrets / CI / explicit override)
    /// 2. Windows Credential Manager (`keyring` crate on Windows)
    /// 3. User-only local JSON fallback in `%APPDATA%/kanalcast/secrets.local.json`
    pub fn get(key: SecretKey) -> Option<String> {
        if let Ok(val) = std::env::var(key.env_name()) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }

        #[cfg(target_os = "windows")]
        {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key.env_name()) {
                if let Ok(val) = entry.get_password() {
                    if !val.trim().is_empty() {
                        return Some(val);
                    }
                }
            }
        }

        if let Ok(map) = Self::read_fallback_map() {
            if let Some(val) = map.get(key.env_name()) {
                if !val.trim().is_empty() {
                    return Some(val.clone());
                }
            }
        }
        None
    }

    pub fn set(key: SecretKey, value: &str) -> Result<()> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Self::delete(key);
        }

        #[cfg(target_os = "windows")]
        {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key.env_name()) {
                if entry.set_password(trimmed).is_ok() {
                    // Clean up any stale fallback entry for this key so credentials are never duplicated.
                    if let Ok(mut map) = Self::read_fallback_map() {
                        if map.remove(key.env_name()).is_some() {
                            let _ = Self::write_fallback_map(&map);
                        }
                    }
                    return Ok(());
                }
            }
        }

        let mut map = Self::read_fallback_map().unwrap_or_default();
        map.insert(key.env_name().to_string(), trimmed.to_string());
        Self::write_fallback_map(&map)
    }

    pub fn delete(key: SecretKey) -> Result<()> {
        #[cfg(target_os = "windows")]
        {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key.env_name()) {
                let _ = entry.delete_credential();
            }
        }

        let mut map = Self::read_fallback_map().unwrap_or_default();
        if map.remove(key.env_name()).is_some() {
            Self::write_fallback_map(&map)?;
        }
        Ok(())
    }

    /// Resolves the Whisper API key: prefers dedicated `WHISPER_API_KEY`, falling back to
    /// `LLM_API_KEY` only when Whisper targets the exact same OpenAI or OpenAI-compatible origin.
    pub fn whisper_api_key(cfg: &AppConfig) -> Option<String> {
        if let Some(key) = Self::get(SecretKey::WhisperApiKey) {
            return Some(key);
        }
        let w_base = cfg.whisper_base_url.trim().trim_end_matches('/');
        if cfg.llm_provider.eq_ignore_ascii_case("openai") {
            if w_base.is_empty() || w_base.eq_ignore_ascii_case("https://api.openai.com/v1") {
                return Self::get(SecretKey::LlmApiKey);
            }
            return None;
        }
        if cfg.llm_provider.eq_ignore_ascii_case("openai_compatible") {
            let l_base = cfg.llm_base_url.trim().trim_end_matches('/');
            if !l_base.is_empty() && (w_base.is_empty() || w_base.eq_ignore_ascii_case(l_base)) {
                return Self::get(SecretKey::LlmApiKey);
            }
        }
        None
    }

    fn fallback_path() -> Result<PathBuf> {
        Ok(data_dir()?.join("secrets.local.json"))
    }

    fn read_fallback_map() -> Result<HashMap<String, String>> {
        let path = Self::fallback_path()?;
        if !path.exists() {
            return Ok(HashMap::new());
        }
        let raw = std::fs::read_to_string(&path)?;
        #[cfg(target_os = "windows")]
        {
            if let Some(b64) = raw.trim().strip_prefix("KCDPAPI1:") {
                use base64::Engine;
                let cipher = base64::engine::general_purpose::STANDARD
                    .decode(b64.trim())
                    .map_err(|e| KanalCastError::Crypto(format!("Invalid DPAPI vault base64: {e}")))?;
                let plain = win_dpapi::unprotect(&cipher)?;
                let text = String::from_utf8(plain)
                    .map_err(|e| KanalCastError::Crypto(format!("Invalid DPAPI vault UTF-8: {e}")))?;
                return Ok(serde_json::from_str(&text).unwrap_or_default());
            }
            // Transparently migrate any legacy plaintext Windows fallback vault to DPAPI on read.
            let parsed: HashMap<String, String> = serde_json::from_str(&raw).unwrap_or_default();
            if !parsed.is_empty() {
                let _ = Self::write_fallback_map(&parsed);
            }
            Ok(parsed)
        }
        #[cfg(not(target_os = "windows"))]
        {
            Ok(serde_json::from_str(&raw).unwrap_or_default())
        }
    }

    fn write_fallback_map(map: &HashMap<String, String>) -> Result<()> {
        let path = Self::fallback_path()?;
        if map.is_empty() {
            if path.exists() {
                let _ = std::fs::remove_file(&path);
            }
            return Ok(());
        }
        let raw = serde_json::to_string_pretty(map)?;
        #[cfg(target_os = "windows")]
        {
            use base64::Engine;
            let encrypted = win_dpapi::protect(raw.as_bytes())?;
            let envelope = format!(
                "KCDPAPI1:{}",
                base64::engine::general_purpose::STANDARD.encode(encrypted)
            );
            atomic_write_file(&path, envelope.as_bytes(), true)
        }
        #[cfg(not(target_os = "windows"))]
        {
            atomic_write_file(&path, raw.as_bytes(), true)
        }
    }

    /// Reads env, OS Credential Manager, and fallback JSON in a single pass so status checks
    /// never perform 30+ redundant disk/keyring round-trips.
    pub fn snapshot_present_keys() -> HashSet<SecretKey> {
        let fallback = Self::read_fallback_map().unwrap_or_default();
        let mut present = HashSet::new();

        for &key in SecretKey::ALL {
            if let Ok(val) = std::env::var(key.env_name()) {
                if !val.trim().is_empty() {
                    present.insert(key);
                    continue;
                }
            }

            #[cfg(target_os = "windows")]
            {
                if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key.env_name()) {
                    if let Ok(val) = entry.get_password() {
                        if !val.trim().is_empty() {
                            present.insert(key);
                            continue;
                        }
                    }
                }
            }

            if let Some(val) = fallback.get(key.env_name()) {
                if !val.trim().is_empty() {
                    present.insert(key);
                }
            }
        }
        present
    }

    pub fn status_report(cfg: &AppConfig) -> Vec<PlatformCredentialStatus> {
        Self::status_and_saved_keys(cfg).0
    }

    pub fn status_and_saved_keys(
        cfg: &AppConfig,
    ) -> (Vec<PlatformCredentialStatus>, Vec<String>) {
        let present = Self::snapshot_present_keys();
        let has = |k: SecretKey| present.contains(&k);

        let saved_keys: Vec<String> = SecretKey::ALL
            .iter()
            .filter(|k| present.contains(k))
            .map(|k| k.env_name().to_string())
            .collect();

        let yt_client = has(SecretKey::YoutubeClientId) && has(SecretKey::YoutubeClientSecret);
        let yt_token = has(SecretKey::YoutubeRefreshToken);

        let meta_client = has(SecretKey::MetaAppId) && has(SecretKey::MetaAppSecret);
        let meta_token = has(SecretKey::MetaAccessToken);

        let th_client = has(SecretKey::ThreadsAppId) && has(SecretKey::ThreadsAppSecret);
        let th_token = has(SecretKey::ThreadsAccessToken);

        let tt_client = has(SecretKey::TiktokClientKey) && has(SecretKey::TiktokClientSecret);
        let tt_token = has(SecretKey::TiktokRefreshToken);

        let r2_ready = !cfg.r2_account_id.is_empty()
            && !cfg.r2_bucket.is_empty()
            && has(SecretKey::R2AccessKeyId)
            && has(SecretKey::R2SecretAccessKey);

        let llm_is_local = cfg.llm_provider.eq_ignore_ascii_case("openai_compatible")
            && is_localhost_url(&cfg.llm_base_url);
        let llm_ready = has(SecretKey::LlmApiKey) || llm_is_local;

        let yt_lifecycle = if !yt_token {
            None
        } else if cfg.youtube_token_mode == "testing" || cfg.youtube_token_expires_at.is_some() {
            Some("testing_7d".to_string())
        } else if cfg.youtube_token_mode == "production" {
            Some("production".to_string())
        } else {
            None
        };

        let meta_lifecycle = if meta_token && cfg.meta_token_expires_at.is_some() {
            Some("expires_60d".to_string())
        } else {
            None
        };

        let threads_lifecycle = if th_token {
            Some("refreshable_60d".to_string())
        } else {
            None
        };

        let tiktok_lifecycle = if tt_token && cfg.tiktok_token_expires_at.is_some() {
            Some("expires_365d".to_string())
        } else {
            None
        };

        let llm_mode = if cfg.llm_provider.eq_ignore_ascii_case("openai_compatible") {
            let host = url::Url::parse(cfg.llm_base_url.trim())
                .ok()
                .and_then(|u| u.host_str().map(String::from))
                .unwrap_or_else(|| "custom".into());
            format!("openai_compatible ({host} / {})", cfg.llm_model)
        } else {
            format!("{} ({})", cfg.llm_provider, cfg.llm_model)
        };

        let report = vec![
            PlatformCredentialStatus {
                platform: "youtube".into(),
                configured: yt_client,
                has_token: yt_token,
                mode: if cfg.youtube_audit_locked_private {
                    "Pre-Audit (Private Lock)".into()
                } else {
                    "Verified (Public + Native publishAt)".into()
                },
                details: format!(
                    "Category {}, Lang '{}'",
                    cfg.youtube_default_category_id, cfg.default_language
                ),
                expires_at: cfg.youtube_token_expires_at.clone(),
                token_lifecycle: yt_lifecycle,
            },
            PlatformCredentialStatus {
                platform: "instagram".into(),
                configured: meta_client && !cfg.meta_ig_user_id.is_empty(),
                has_token: meta_token,
                mode: "Graph v25.0 Reels (Direct Binary + R2 Cron)".into(),
                details: if cfg.meta_ig_user_id.is_empty() {
                    "Set META_IG_USER_ID (R2 optional, cron only)".into()
                } else {
                    format!("IG Business ID: {}", cfg.meta_ig_user_id)
                },
                expires_at: cfg.meta_token_expires_at.clone(),
                token_lifecycle: meta_lifecycle.clone(),
            },
            PlatformCredentialStatus {
                platform: "facebook".into(),
                configured: meta_client && !cfg.meta_page_id.is_empty(),
                has_token: meta_token,
                mode: "Graph v25.0 Direct Upload + Native Schedule".into(),
                details: if cfg.meta_page_id.is_empty() {
                    "Set META_PAGE_ID (no R2 needed)".into()
                } else {
                    format!("Page ID: {}", cfg.meta_page_id)
                },
                expires_at: cfg.meta_token_expires_at.clone(),
                token_lifecycle: meta_lifecycle,
            },
            PlatformCredentialStatus {
                platform: "threads".into(),
                configured: th_client && !cfg.threads_user_id.is_empty(),
                has_token: th_token,
                mode: "Threads API v1.0 (Text Direct / Video via R2)".into(),
                details: if cfg.threads_user_id.is_empty() {
                    "Set THREADS_USER_ID (separate Meta Threads App)".into()
                } else {
                    format!("Threads User ID: {}", cfg.threads_user_id)
                },
                expires_at: cfg.threads_token_expires_at.clone(),
                token_lifecycle: threads_lifecycle,
            },
            PlatformCredentialStatus {
                platform: "tiktok".into(),
                configured: tt_client,
                has_token: tt_token,
                mode: format!("Content Posting v2 ({})", cfg.tiktok_post_mode),
                details: "Chunked FILE_UPLOAD (10 MB chunks)".into(),
                expires_at: cfg.tiktok_token_expires_at.clone(),
                token_lifecycle: tiktok_lifecycle,
            },
            PlatformCredentialStatus {
                platform: "cloudflare_r2".into(),
                configured: r2_ready,
                has_token: r2_ready,
                mode: if has(SecretKey::QueueEncryptionKey) {
                    "Encrypted Queue (AES-256-GCM) + Temp Media".into()
                } else {
                    "Private Bucket Queue + Temp Media".into()
                },
                details: format!("Bucket: {}", cfg.r2_bucket),
                expires_at: None,
                token_lifecycle: None,
            },
            PlatformCredentialStatus {
                platform: "llm_assistant".into(),
                configured: llm_ready,
                has_token: llm_ready,
                mode: llm_mode,
                details: "Optional AI title/hook/tag enhancer".into(),
                expires_at: None,
                token_lifecycle: None,
            },
        ];

        (report, saved_keys)
    }
}

#[cfg(target_os = "windows")]
mod win_dpapi {
    use crate::error::{KanalCastError, Result};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(plaintext.len())
                .map_err(|_| KanalCastError::Crypto("Secret vault too large for DPAPI.".into()))?,
            pbData: plaintext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pbData.is_null() {
            return Err(KanalCastError::Crypto(
                "Windows DPAPI CryptProtectData failed.".into(),
            ));
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) }
                .to_vec();
        unsafe {
            LocalFree(out_blob.pbData as _);
        }
        Ok(bytes)
    }

    pub fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(ciphertext.len())
                .map_err(|_| KanalCastError::Crypto("Encrypted vault too large for DPAPI.".into()))?,
            pbData: ciphertext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pbData.is_null() {
            return Err(KanalCastError::Crypto(
                "Windows DPAPI CryptUnprotectData failed.".into(),
            ));
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) }
                .to_vec();
        unsafe {
            LocalFree(out_blob.pbData as _);
        }
        Ok(bytes)
    }
}
