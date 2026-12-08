use crate::error::{KanalCastError, Result};
use crate::models::PlatformCredentialStatus;
use crate::seo::is_localhost_url;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zeroize::Zeroizing;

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

fn detect_default_binary(name: &str) -> String {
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

/// Validates optional publish-failure alert webhook URL against an explicit allowlist of
/// Discord, Slack, and Telegram HTTPS endpoints (anti-SSRF).
pub fn validate_alert_webhook_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    const ALLOWED_WEBHOOK_HOSTS: &[&str] = &[
        "discord.com",
        "discordapp.com",
        "hooks.slack.com",
        "api.telegram.org",
    ];
    let parsed = crate::http::validate_https_url_hosts(
        trimmed,
        ALLOWED_WEBHOOK_HOSTS,
        "alert webhook URL",
    )?;
    Ok(parsed.to_string())
}

const BACKUP_MAGIC: &[u8; 6] = b"KCBKP1";
const BACKUP_KDF_ROUNDS: u32 = 50_000;

fn derive_backup_key(passphrase: &str, salt: &[u8; 16]) -> [u8; 32] {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    type HmacSha256 = Hmac<Sha256>;
    // PBKDF2-HMAC-SHA256 single 32-byte block (RFC 2898) using existing hmac + sha2 crates.
    let mut mac = <HmacSha256 as Mac>::new_from_slice(passphrase.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(salt);
    mac.update(&1u32.to_be_bytes());
    let mut u: [u8; 32] = mac.finalize().into_bytes().into();
    let mut out = u;
    for _ in 1..BACKUP_KDF_ROUNDS {
        let mut step = <HmacSha256 as Mac>::new_from_slice(passphrase.as_bytes())
            .expect("HMAC accepts any key length");
        step.update(&u);
        u = step.finalize().into_bytes().into();
        for i in 0..32 {
            out[i] ^= u[i];
        }
    }
    out
}

/// Exports `config.toml` and `kanalcast.db` (NEVER secrets or OAuth tokens) into a portable
/// `.zip` archive, optionally encrypted with AES-256-GCM using `passphrase`.
pub fn export_workspace_backup(
    db: &crate::db::Database,
    dest_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    db.checkpoint_for_backup()?;
    let cfg_dir = data_dir()?;
    export_workspace_backup_from_dir(&cfg_dir, dest_path, passphrase)
}

fn export_workspace_backup_from_dir(
    cfg_dir: &Path,
    dest_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
    use rand::RngCore;
    use zip::write::SimpleFileOptions;

    let mut zip_buf = std::io::Cursor::new(Vec::<u8>::new());
    let mut included = Vec::new();
    {
        let mut zw = zip::ZipWriter::new(&mut zip_buf);
        let opts = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for name in ["config.toml", "kanalcast.db"] {
            let src = cfg_dir.join(name);
            if src.is_file() {
                let bytes = std::fs::read(&src)?;
                zw.start_file(name, opts)
                    .map_err(|e| KanalCastError::Config(format!("Backup zip failed: {e}")))?;
                zw.write_all(&bytes)?;
                included.push(name.to_string());
            }
        }
        zw.finish()
            .map_err(|e| KanalCastError::Config(format!("Backup zip finish failed: {e}")))?;
    }
    let plain_zip = zip_buf.into_inner();
    let pass = passphrase.map(str::trim).filter(|s| !s.is_empty());
    let final_bytes = if let Some(pw) = pass {
        let mut salt = [0u8; 16];
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut salt);
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let key = Zeroizing::new(derive_backup_key(pw, &salt));
        let cipher = Aes256Gcm::new_from_slice(&*key)
            .map_err(|e| KanalCastError::Crypto(e.to_string()))?;
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plain_zip.as_slice())
            .map_err(|e| KanalCastError::Crypto(format!("Backup encryption failed: {e}")))?;
        let mut out = Vec::with_capacity(6 + 16 + 12 + ct.len());
        out.extend_from_slice(BACKUP_MAGIC);
        out.extend_from_slice(&salt);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ct);
        out
    } else {
        plain_zip
    };

    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(dest_path, final_bytes)?;
    Ok(included)
}

/// Restores `config.toml` and/or `kanalcast.db` from a backup archive created by
/// `export_workspace_backup`, strictly allowlisting filenames and validating TOML/SQLite headers.
pub fn import_workspace_backup(
    src_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    let cfg_dir = data_dir()?;
    import_workspace_backup_into_dir(&cfg_dir, src_path, passphrase)
}

fn import_workspace_backup_into_dir(
    cfg_dir: &Path,
    src_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
    use std::io::Read;

    let meta = std::fs::metadata(src_path)?;
    if meta.len() > 256 * 1024 * 1024 {
        return Err(KanalCastError::Validation(
            "Backup file exceeds 256 MB safety limit.".into(),
        ));
    }
    let raw = std::fs::read(src_path)?;
    let zip_bytes = if raw.starts_with(BACKUP_MAGIC) {
        if raw.len() < 6 + 16 + 12 + 16 {
            return Err(KanalCastError::Crypto("Malformed encrypted backup file.".into()));
        }
        let pw = passphrase
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                KanalCastError::Crypto("This backup is encrypted; enter its passphrase to restore.".into())
            })?;
        let mut salt = [0u8; 16];
        salt.copy_from_slice(&raw[6..22]);
        let nonce = Nonce::from_slice(&raw[22..34]);
        let key = Zeroizing::new(derive_backup_key(pw, &salt));
        let cipher = Aes256Gcm::new_from_slice(&*key)
            .map_err(|e| KanalCastError::Crypto(e.to_string()))?;
        cipher
            .decrypt(nonce, &raw[34..])
            .map_err(|_| KanalCastError::Crypto("Wrong backup passphrase or corrupted archive.".into()))?
    } else {
        raw
    };

    let mut zr = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))
        .map_err(|e| KanalCastError::Validation(format!("Invalid backup zip archive: {e}")))?;
    let mut restored = Vec::new();
    for i in 0..zr.len() {
        let mut entry = zr
            .by_index(i)
            .map_err(|e| KanalCastError::Validation(format!("Backup read error: {e}")))?;
        let name = entry
            .name()
            .map_err(|e| KanalCastError::Validation(format!("Invalid backup entry name: {e}")))?
            .to_string();
        if name != "config.toml" && name != "kanalcast.db" {
            continue;
        }
        if entry.size() > 200 * 1024 * 1024 {
            return Err(KanalCastError::Validation(format!(
                "Backup entry '{name}' exceeds safety size limit."
            )));
        }
        let mut buf = Vec::with_capacity(entry.size().min(16 * 1024 * 1024) as usize);
        entry.read_to_end(&mut buf)?;
        if name == "config.toml" {
            let txt = String::from_utf8(buf.clone())
                .map_err(|_| KanalCastError::Validation("Backup config.toml is not valid UTF-8.".into()))?;
            let _: AppConfig = toml::from_str(&txt)
                .map_err(|e| KanalCastError::Validation(format!("Invalid backup config.toml: {e}")))?;
        } else if name == "kanalcast.db" && !buf.starts_with(b"SQLite format 3\0") {
            return Err(KanalCastError::Validation(
                "Backup kanalcast.db does not have a valid SQLite header.".into(),
            ));
        }
        let target = cfg_dir.join(&name);
        atomic_write_file(&target, &buf, false)?;
        if name == "kanalcast.db" {
            let _ = std::fs::remove_file(cfg_dir.join("kanalcast.db-wal"));
            let _ = std::fs::remove_file(cfg_dir.join("kanalcast.db-shm"));
        }
        restored.push(name);
    }
    if restored.is_empty() {
        return Err(KanalCastError::Validation(
            "Backup archive contains neither config.toml nor kanalcast.db.".into(),
        ));
    }
    Ok(restored)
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
    LlmApiKeyGemini,
    LlmApiKeyOpenai,
    LlmApiKeyCompatible,
    LlmApiKeyAnthropic,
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
        SecretKey::LlmApiKeyGemini,
        SecretKey::LlmApiKeyOpenai,
        SecretKey::LlmApiKeyCompatible,
        SecretKey::LlmApiKeyAnthropic,
        SecretKey::WhisperApiKey,
    ];

    pub fn for_llm_provider(provider: &str) -> Self {
        match provider.trim().to_ascii_lowercase().as_str() {
            "gemini" => Self::LlmApiKeyGemini,
            "openai" => Self::LlmApiKeyOpenai,
            "openai_compatible" => Self::LlmApiKeyCompatible,
            "anthropic" => Self::LlmApiKeyAnthropic,
            _ => Self::LlmApiKey,
        }
    }

    pub fn is_llm_or_whisper_key(&self) -> bool {
        matches!(
            self,
            Self::LlmApiKey
                | Self::LlmApiKeyGemini
                | Self::LlmApiKeyOpenai
                | Self::LlmApiKeyCompatible
                | Self::LlmApiKeyAnthropic
                | Self::WhisperApiKey
        )
    }

    /// Only user-entered AI/Whisper API keys may be revealed on demand over desktop IPC.
    /// OAuth tokens, client secrets, R2 keys, and the AES-256-GCM queue encryption key are write-only.
    pub fn is_revealable_in_ui(&self) -> bool {
        self.is_llm_or_whisper_key()
    }

    /// OAuth access/refresh tokens and the AES-256-GCM master encryption key never expose
    /// trailing characters in masked status hints.
    pub fn allows_masked_hint(&self) -> bool {
        !matches!(
            self,
            Self::YoutubeRefreshToken
                | Self::MetaAccessToken
                | Self::ThreadsAccessToken
                | Self::TiktokRefreshToken
                | Self::QueueEncryptionKey
        )
    }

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
            SecretKey::LlmApiKeyGemini => "LLM_API_KEY_GEMINI",
            SecretKey::LlmApiKeyOpenai => "LLM_API_KEY_OPENAI",
            SecretKey::LlmApiKeyCompatible => "LLM_API_KEY_COMPATIBLE",
            SecretKey::LlmApiKeyAnthropic => "LLM_API_KEY_ANTHROPIC",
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
            "LLM_API_KEY_GEMINI" => Some(Self::LlmApiKeyGemini),
            "LLM_API_KEY_OPENAI" => Some(Self::LlmApiKeyOpenai),
            "LLM_API_KEY_COMPATIBLE" => Some(Self::LlmApiKeyCompatible),
            "LLM_API_KEY_ANTHROPIC" => Some(Self::LlmApiKeyAnthropic),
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

fn prefer_env_overrides() -> bool {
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

/// Extracts a normalized `scheme://host:port` origin string for safe host-equality checks.
pub fn url_origin_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    let origin = parsed.origin();
    if !origin.is_tuple() {
        return None;
    }
    Some(origin.ascii_serialization().to_ascii_lowercase())
}

impl SecretStore {
    /// Rejects accidental misconfiguration such as pasting a Base URL into an API key field.
    pub fn validate_secret_value(key: SecretKey, value: &str) -> Result<()> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        if trimmed.chars().any(|c| c.is_control()) {
            return Err(KanalCastError::Validation(
                "Secret value cannot contain newline or control characters.".into(),
            ));
        }
        if key.is_llm_or_whisper_key() {
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") {
                return Err(KanalCastError::Validation(
                    "API key looks like a URL (http:// or https://). Paste the API key itself here, not the AI Base URL."
                        .into(),
                ));
            }
            if trimmed.chars().any(char::is_whitespace) {
                return Err(KanalCastError::Validation(
                    "API key cannot contain spaces. Make sure you copied only the key.".into(),
                ));
            }
        }
        Ok(())
    }

    /// Produces a minimal redacted preview (at most the last 4 characters, e.g. `••••Ikfr`)
    /// for user-entered API keys/IDs only. OAuth tokens and AES master keys return empty hints.
    pub fn mask_secret_hint(key: SecretKey, raw: &str) -> String {
        let trimmed = raw.trim();
        if key.is_llm_or_whisper_key() {
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") {
                return "INVALID_URL".to_string();
            }
        }
        if !key.allows_masked_hint() {
            return String::new();
        }
        let chars: Vec<char> = trimmed.chars().collect();
        if chars.len() >= 16 {
            let tail: String = chars[chars.len() - 4..].iter().collect();
            format!("••••{tail}")
        } else {
            "••••••••".to_string()
        }
    }

    /// Reads ONLY from persistent local storage (Windows Credential Manager or DPAPI vault),
    /// never falling back to ambient OS environment variables.
    pub fn get_stored_only(key: SecretKey) -> Option<String> {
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

    /// Lookup order:
    /// - In CI (`GITHUB_ACTIONS` / `CI` / `KANALCAST_PREFER_ENV`): Env var -> OS Credential Manager -> DPAPI fallback
    /// - On Local Desktop: OS Credential Manager -> DPAPI fallback -> Env var fallback
    pub fn get(key: SecretKey) -> Option<String> {
        let env_first = prefer_env_overrides();
        if env_first {
            if let Ok(val) = std::env::var(key.env_name()) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }

        if let Some(stored) = Self::get_stored_only(key) {
            return Some(stored);
        }

        if !env_first {
            if let Ok(val) = std::env::var(key.env_name()) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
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
        Self::validate_secret_value(key, trimmed)?;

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
                    Self::cleanup_corrupted_legacy_llm_key(key);
                    return Ok(());
                }
                // Remove any stale keyring value before writing to the DPAPI fallback so the old
                // keyring entry cannot shadow the newly saved value on future reads.
                let _ = entry.delete_credential();
            }
        }

        let mut map = Self::read_fallback_map()?;
        map.insert(key.env_name().to_string(), trimmed.to_string());
        Self::write_fallback_map(&map)?;
        Self::cleanup_corrupted_legacy_llm_key(key);
        Ok(())
    }

    /// Migrates a stored legacy `LLM_API_KEY` into the previous provider's isolated key slot
    /// before switching providers so the legacy key can never be sent to a new provider/host.
    pub fn migrate_legacy_llm_key_on_provider_change(prev_provider: &str, next_provider: &str) {
        if prev_provider.trim().eq_ignore_ascii_case(next_provider.trim()) {
            return;
        }
        let Some(legacy) = Self::get_stored_only(SecretKey::LlmApiKey) else {
            return;
        };
        let prev_slot = SecretKey::for_llm_provider(prev_provider);
        if prev_slot != SecretKey::LlmApiKey
            && Self::get_stored_only(prev_slot).is_none()
            && Self::validate_secret_value(prev_slot, &legacy).is_ok()
        {
            let _ = Self::set(prev_slot, &legacy);
        }
        let _ = Self::delete(SecretKey::LlmApiKey);
    }

    /// If a user saves a valid provider-specific LLM key while an older legacy `LLM_API_KEY`
    /// entry contains a corrupted URL (`http://...` / `https://...`), remove the corrupted legacy entry.
    fn cleanup_corrupted_legacy_llm_key(saved_key: SecretKey) {
        if matches!(
            saved_key,
            SecretKey::LlmApiKeyGemini
                | SecretKey::LlmApiKeyOpenai
                | SecretKey::LlmApiKeyCompatible
                | SecretKey::LlmApiKeyAnthropic
        ) {
            if let Some(legacy) = Self::get_stored_only(SecretKey::LlmApiKey) {
                let lower = legacy.trim().to_ascii_lowercase();
                if lower.starts_with("http://") || lower.starts_with("https://") {
                    let _ = Self::delete(SecretKey::LlmApiKey);
                }
            }
        }
    }

    pub fn delete(key: SecretKey) -> Result<()> {
        #[cfg(target_os = "windows")]
        {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key.env_name()) {
                let _ = entry.delete_credential();
            }
        }

        let mut map = Self::read_fallback_map()?;
        if map.remove(key.env_name()).is_some() {
            Self::write_fallback_map(&map)?;
        }
        Ok(())
    }

    /// Resolves the LLM API key for `provider`: prefers the provider-specific key
    /// (`LLM_API_KEY_GEMINI`, `LLM_API_KEY_OPENAI`, `LLM_API_KEY_COMPATIBLE`, `LLM_API_KEY_ANTHROPIC`),
    /// falling back to legacy `LLM_API_KEY` only when `provider` matches the currently saved `cfg.llm_provider`.
    pub fn llm_api_key_for_provider(cfg: &AppConfig, provider: &str) -> Option<String> {
        let dedicated = SecretKey::for_llm_provider(provider);
        if dedicated != SecretKey::LlmApiKey {
            if let Some(key) = Self::get(dedicated) {
                return Some(key);
            }
        }
        if cfg.llm_provider.eq_ignore_ascii_case(provider.trim()) {
            return Self::get(SecretKey::LlmApiKey);
        }
        None
    }

    /// Resolves the Whisper API key for a concrete target `endpoint_url`, enforcing strict origin
    /// matching so a custom `LLM_API_KEY_COMPATIBLE` is never sent to `api.openai.com` and a
    /// dedicated OpenAI `WHISPER_API_KEY` is never sent to an unrelated third-party LLM host.
    pub fn whisper_api_key_for_endpoint(cfg: &AppConfig, endpoint_url: &str) -> Option<String> {
        let target_origin = url_origin_key(endpoint_url)?;
        let saved_w_origin = if cfg.whisper_base_url.trim().is_empty() {
            Some("https://api.openai.com".to_string())
        } else {
            url_origin_key(&cfg.whisper_base_url)
        };

        if let Some(key) = Self::get(SecretKey::WhisperApiKey) {
            if saved_w_origin.as_deref() == Some(target_origin.as_str()) {
                return Some(key);
            }
            return None;
        }

        if cfg.llm_provider.eq_ignore_ascii_case("openai")
            && target_origin == "https://api.openai.com"
        {
            return Self::llm_api_key_for_provider(cfg, "openai");
        }
        if cfg.llm_provider.eq_ignore_ascii_case("openai_compatible")
            && url_origin_key(&cfg.llm_base_url).as_deref() == Some(target_origin.as_str())
        {
            return Self::llm_api_key_for_provider(cfg, "openai_compatible");
        }
        None
    }

    /// Resolves the Whisper API key for the currently configured online Whisper endpoint.
    pub fn whisper_api_key(cfg: &AppConfig) -> Option<String> {
        let has_dedicated = Self::get(SecretKey::WhisperApiKey).is_some();
        let effective_base = if !cfg.whisper_base_url.trim().is_empty() {
            cfg.whisper_base_url.trim()
        } else if !has_dedicated
            && cfg.llm_provider.eq_ignore_ascii_case("openai_compatible")
            && !cfg.llm_base_url.trim().is_empty()
        {
            cfg.llm_base_url.trim()
        } else {
            "https://api.openai.com/v1"
        };
        Self::whisper_api_key_for_endpoint(cfg, effective_base)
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
            static WARNED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
            WARNED.get_or_init(|| {
                tracing::warn!(
                    "OS keyring is unavailable on non-Windows builds; secrets are persisted in '{}' with 0600 file permissions.",
                    path.display()
                );
            });
            atomic_write_file(&path, raw.as_bytes(), true)
        }
    }

    /// Reads OS Credential Manager, fallback vault, and env in a single pass, returning only
    /// safe redacted hints (plaintext values are masked immediately and never returned).
    pub fn snapshot_secret_hints() -> HashMap<SecretKey, String> {
        let fallback = Self::read_fallback_map().unwrap_or_default();
        let env_first = prefer_env_overrides();
        let mut hints = HashMap::new();

        for &key in SecretKey::ALL {
            let mut found: Option<String> = None;

            if env_first {
                if let Ok(val) = std::env::var(key.env_name()) {
                    if !val.trim().is_empty() {
                        found = Some(val);
                    }
                }
            }

            #[cfg(target_os = "windows")]
            if found.is_none() {
                if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, key.env_name()) {
                    if let Ok(val) = entry.get_password() {
                        if !val.trim().is_empty() {
                            found = Some(val);
                        }
                    }
                }
            }

            if found.is_none() {
                if let Some(val) = fallback.get(key.env_name()) {
                    if !val.trim().is_empty() {
                        found = Some(val.clone());
                    }
                }
            }

            if !env_first && found.is_none() {
                if let Ok(val) = std::env::var(key.env_name()) {
                    if !val.trim().is_empty() {
                        found = Some(val);
                    }
                }
            }

            if let Some(raw) = found {
                let guarded = Zeroizing::new(raw);
                hints.insert(key, Self::mask_secret_hint(key, &guarded));
            }
        }
        hints
    }

    pub fn snapshot_present_keys() -> HashSet<SecretKey> {
        Self::snapshot_secret_hints().into_keys().collect()
    }

    pub fn status_report(cfg: &AppConfig) -> Vec<PlatformCredentialStatus> {
        Self::status_and_saved_key_hints(cfg).0
    }

    pub fn status_and_saved_keys(
        cfg: &AppConfig,
    ) -> (Vec<PlatformCredentialStatus>, Vec<String>) {
        let (report, keys, _) = Self::status_and_saved_key_hints(cfg);
        (report, keys)
    }

    pub fn status_and_saved_key_hints(
        cfg: &AppConfig,
    ) -> (
        Vec<PlatformCredentialStatus>,
        Vec<String>,
        HashMap<String, String>,
    ) {
        let hints = Self::snapshot_secret_hints();
        let has = |k: SecretKey| hints.contains_key(&k);

        let saved_keys: Vec<String> = SecretKey::ALL
            .iter()
            .filter(|k| hints.contains_key(k))
            .map(|k| k.env_name().to_string())
            .collect();

        let saved_hints: HashMap<String, String> = SecretKey::ALL
            .iter()
            .filter_map(|k| {
                hints
                    .get(k)
                    .filter(|h| !h.is_empty())
                    .map(|h| (k.env_name().to_string(), h.clone()))
            })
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
        let active_llm_key = SecretKey::for_llm_provider(&cfg.llm_provider);
        let active_llm_hint = hints
            .get(&active_llm_key)
            .or_else(|| hints.get(&SecretKey::LlmApiKey));
        let has_valid_llm_key = active_llm_hint
            .map(|h| h != "INVALID_URL")
            .unwrap_or(false);
        let llm_ready = has_valid_llm_key || llm_is_local;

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

        (report, saved_keys, saved_hints)
    }
}

/// Encrypts a short-lived local secret file payload using Windows DPAPI (`KCDPAPI1:` envelope)
/// on Windows, or returns raw UTF-8 bytes (written with `0600` permissions) on Unix.
pub(crate) fn seal_local_text(raw: &str) -> Result<Vec<u8>> {
    #[cfg(target_os = "windows")]
    {
        use base64::Engine;
        let encrypted = win_dpapi::protect(raw.as_bytes())?;
        let envelope = format!(
            "KCDPAPI1:{}",
            base64::engine::general_purpose::STANDARD.encode(encrypted)
        );
        Ok(envelope.into_bytes())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(raw.as_bytes().to_vec())
    }
}

/// Decrypts a `KCDPAPI1:` envelope on Windows, transparently falling back to plaintext for legacy files.
pub(crate) fn open_local_text(raw: &str) -> Result<String> {
    #[cfg(target_os = "windows")]
    {
        if let Some(b64) = raw.trim().strip_prefix("KCDPAPI1:") {
            use base64::Engine;
            let cipher = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map_err(|e| KanalCastError::Crypto(format!("Invalid DPAPI payload base64: {e}")))?;
            let plain = win_dpapi::unprotect(&cipher)?;
            return String::from_utf8(plain)
                .map_err(|e| KanalCastError::Crypto(format!("Invalid DPAPI payload UTF-8: {e}")));
        }
    }
    Ok(raw.to_string())
}

#[cfg(target_os = "windows")]
mod win_dpapi {
    use crate::error::{KanalCastError, Result};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use zeroize::Zeroize;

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
        let bytes = unsafe {
            let slice = std::slice::from_raw_parts_mut(out_blob.pbData, out_blob.cbData as usize);
            let copied = slice.to_vec();
            slice.zeroize();
            LocalFree(out_blob.pbData as _);
            copied
        };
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
        let bytes = unsafe {
            let slice = std::slice::from_raw_parts_mut(out_blob.pbData, out_blob.cbData as usize);
            let copied = slice.to_vec();
            slice.zeroize();
            LocalFree(out_blob.pbData as _);
            copied
        };
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_validation_rejects_url_in_api_key_fields() {
        assert!(SecretStore::validate_secret_value(
            SecretKey::LlmApiKeyCompatible,
            "https://api.inferhub.dev/v1"
        )
        .is_err());
        assert!(SecretStore::validate_secret_value(
            SecretKey::LlmApiKey,
            "http://127.0.0.1:11434/v1"
        )
        .is_err());
        assert!(SecretStore::validate_secret_value(
            SecretKey::WhisperApiKey,
            "sk-key with spaces"
        )
        .is_err());
        assert!(SecretStore::validate_secret_value(
            SecretKey::LlmApiKeyCompatible,
            "sk-example-valid-key-1234567890"
        )
        .is_ok());
    }

    #[test]
    fn secret_mask_hint_redacts_safely_and_flags_urls() {
        assert_eq!(
            SecretStore::mask_secret_hint(
                SecretKey::LlmApiKeyCompatible,
                "https://api.inferhub.dev/v1"
            ),
            "INVALID_URL"
        );
        assert_eq!(
            SecretStore::mask_secret_hint(
                SecretKey::LlmApiKeyCompatible,
                "sk-airo-1234567890abcdef"
            ),
            "••••cdef"
        );
        assert_eq!(
            SecretStore::mask_secret_hint(SecretKey::LlmApiKey, "short"),
            "••••••••"
        );
        // OAuth tokens and AES master encryption key never leak trailing characters.
        assert_eq!(
            SecretStore::mask_secret_hint(
                SecretKey::YoutubeRefreshToken,
                "1//0g_very_long_oauth_refresh_token_secret"
            ),
            ""
        );
        assert_eq!(
            SecretStore::mask_secret_hint(
                SecretKey::QueueEncryptionKey,
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            ),
            ""
        );
    }

    #[test]
    fn reveal_allowlist_forbids_tokens_r2_and_master_keys() {
        assert!(SecretKey::LlmApiKeyCompatible.is_revealable_in_ui());
        assert!(SecretKey::WhisperApiKey.is_revealable_in_ui());
        assert!(!SecretKey::YoutubeRefreshToken.is_revealable_in_ui());
        assert!(!SecretKey::MetaAccessToken.is_revealable_in_ui());
        assert!(!SecretKey::QueueEncryptionKey.is_revealable_in_ui());
        assert!(!SecretKey::R2SecretAccessKey.is_revealable_in_ui());
        assert!(!SecretKey::YoutubeClientSecret.is_revealable_in_ui());
    }

    #[test]
    fn url_origin_key_normalizes_origins_for_host_isolation() {
        assert_eq!(
            url_origin_key("https://api.inferhub.dev/v1/chat/completions"),
            Some("https://api.inferhub.dev".to_string())
        );
        assert_eq!(
            url_origin_key("https://API.OPENAI.COM/v1/models"),
            Some("https://api.openai.com".to_string())
        );
        assert_ne!(
            url_origin_key("https://api.inferhub.dev/v1"),
            url_origin_key("https://api.openai.com/v1")
        );
        assert_eq!(url_origin_key(""), None);
    }

    #[test]
    fn provider_secret_keys_are_distinct_and_roundtrip() {
        assert_eq!(
            SecretKey::for_llm_provider("gemini"),
            SecretKey::LlmApiKeyGemini
        );
        assert_eq!(
            SecretKey::for_llm_provider("openai"),
            SecretKey::LlmApiKeyOpenai
        );
        assert_eq!(
            SecretKey::for_llm_provider("openai_compatible"),
            SecretKey::LlmApiKeyCompatible
        );
        assert_eq!(
            SecretKey::for_llm_provider("anthropic"),
            SecretKey::LlmApiKeyAnthropic
        );
        for key in [
            SecretKey::LlmApiKeyGemini,
            SecretKey::LlmApiKeyOpenai,
            SecretKey::LlmApiKeyCompatible,
            SecretKey::LlmApiKeyAnthropic,
        ] {
            assert_eq!(SecretKey::from_name(key.env_name()), Some(key));
        }
    }

    #[test]
    fn existing_config_toml_wins_over_ambient_env_unless_ci_mode() {
        let dir = std::env::temp_dir().join(format!("kanalcast-cfg-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_file = dir.join("config.toml");
        let saved = AppConfig {
            llm_provider: "openai_compatible".to_string(),
            llm_base_url: "https://api.inferhub.dev/v1".to_string(),
            llm_model: "ali/deepseek-v4-flash-0731".to_string(),
            ..AppConfig::default()
        };
        let toml_body = toml::to_string_pretty(&saved).unwrap();
        std::fs::write(&cfg_file, toml_body).unwrap();

        let desktop_loaded = AppConfig::load_from_path(&cfg_file, false).unwrap();
        assert_eq!(desktop_loaded.llm_provider, "openai_compatible");
        assert_eq!(desktop_loaded.llm_base_url, "https://api.inferhub.dev/v1");
        assert_eq!(desktop_loaded.llm_model, "ali/deepseek-v4-flash-0731");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn alert_webhook_validation_enforces_https_allowlist() {
        assert_eq!(validate_alert_webhook_url("").unwrap(), "");
        assert!(validate_alert_webhook_url("https://discord.com/api/webhooks/123/abc").is_ok());
        assert!(validate_alert_webhook_url("https://hooks.slack.com/services/T0/B0/XYZ").is_ok());
        assert!(validate_alert_webhook_url("https://api.telegram.org/bot123:abc/sendMessage").is_ok());

        // Block HTTP, private/arbitrary hosts, and embedded credentials.
        assert!(validate_alert_webhook_url("http://discord.com/api/webhooks/123/abc").is_err());
        assert!(validate_alert_webhook_url("https://evil.example.com/webhook").is_err());
        assert!(validate_alert_webhook_url("https://127.0.0.1/webhook").is_err());
        assert!(validate_alert_webhook_url("https://user:pass@discord.com/api/webhooks/1/a").is_err());
    }

    #[test]
    fn encrypted_workspace_backup_roundtrips_and_rejects_wrong_passphrase() {
        let src_dir = std::env::temp_dir().join(format!("kanalcast-bkp-src-{}", Uuid::new_v4()));
        let dst_dir = std::env::temp_dir().join(format!("kanalcast-bkp-dst-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dst_dir).unwrap();

        let cfg = AppConfig {
            timezone: "Asia/Tokyo".to_string(),
            ..AppConfig::default()
        };
        std::fs::write(
            src_dir.join("config.toml"),
            toml::to_string_pretty(&cfg).unwrap(),
        )
        .unwrap();
        // Create a valid minimal SQLite database so header validation passes.
        let _db = crate::db::Database::open(&src_dir.join("kanalcast.db")).unwrap();
        drop(_db);

        let archive = src_dir.join("workspace.kcbkp.zip");
        let included =
            export_workspace_backup_from_dir(&src_dir, &archive, Some("secret-pass-42")).unwrap();
        assert_eq!(included.len(), 2);

        // Wrong or missing passphrase must be rejected.
        assert!(import_workspace_backup_into_dir(&dst_dir, &archive, None).is_err());
        assert!(import_workspace_backup_into_dir(&dst_dir, &archive, Some("wrong-pass")).is_err());

        // Correct passphrase restores both files cleanly.
        let restored =
            import_workspace_backup_into_dir(&dst_dir, &archive, Some("secret-pass-42")).unwrap();
        assert_eq!(restored.len(), 2);
        let loaded = AppConfig::load_from_path(&dst_dir.join("config.toml"), false).unwrap();
        assert_eq!(loaded.timezone, "Asia/Tokyo");
        assert!(dst_dir.join("kanalcast.db").is_file());

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&dst_dir);
    }
}
