use super::{atomic_write_file, data_dir, prefer_env_overrides, vault_rmw_lock, AppConfig};
#[cfg(target_os = "windows")]
use super::dpapi::win_dpapi;
use crate::error::{KanalCastError, Result};
use crate::models::PlatformCredentialStatus;
use crate::seo::is_localhost_url;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use zeroize::Zeroizing;

#[cfg(target_os = "windows")]
const KEYRING_SERVICE: &str = "kanalcast";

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
    /// Returns true when running in CI or explicit env-override mode (`GITHUB_ACTIONS`, `CI`, `KANALCAST_PREFER_ENV`).
    pub fn prefer_env_overrides() -> bool {
        prefer_env_overrides()
    }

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

    pub async fn get_async(key: SecretKey) -> Option<String> {
        tokio::task::spawn_blocking(move || Self::get(key))
            .await
            .ok()
            .flatten()
    }

    pub async fn set_async(key: SecretKey, value: String) -> Result<()> {
        tokio::task::spawn_blocking(move || Self::set(key, &value))
            .await
            .map_err(|e| KanalCastError::Config(format!("Secret save worker failed: {e}")))?
    }

    pub async fn llm_api_key_for_provider_async(cfg: AppConfig, provider: String) -> Option<String> {
        tokio::task::spawn_blocking(move || Self::llm_api_key_for_provider(&cfg, &provider))
            .await
            .ok()
            .flatten()
    }

    pub async fn whisper_api_key_async(cfg: AppConfig) -> Option<String> {
        tokio::task::spawn_blocking(move || Self::whisper_api_key(&cfg))
            .await
            .ok()
            .flatten()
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
                    if let Ok(_vlock) = vault_rmw_lock().lock() {
                        if let Ok(mut map) = Self::read_fallback_map_unlocked() {
                            if map.remove(key.env_name()).is_some() {
                                let _ = Self::write_fallback_map_unlocked(&map);
                            }
                        }
                    }
                    Self::cleanup_corrupted_legacy_llm_key(key);
                    Self::invalidate_oauth_caches_for_key(key);
                    return Ok(());
                }
                // Remove any stale keyring value before writing to the DPAPI fallback so the old
                // keyring entry cannot shadow the newly saved value on future reads.
                let _ = entry.delete_credential();
            }
        }

        {
            let _vlock = vault_rmw_lock()
                .lock()
                .map_err(|_| KanalCastError::Crypto("Secrets vault lock was poisoned.".into()))?;
            let mut map = Self::read_fallback_map_unlocked()?;
            map.insert(key.env_name().to_string(), trimmed.to_string());
            Self::write_fallback_map_unlocked(&map)?;
        }
        Self::cleanup_corrupted_legacy_llm_key(key);
        Self::invalidate_oauth_caches_for_key(key);
        Ok(())
    }

    fn invalidate_oauth_caches_for_key(key: SecretKey) {
        match key {
            SecretKey::YoutubeClientId
            | SecretKey::YoutubeClientSecret
            | SecretKey::YoutubeRefreshToken => {
                crate::platforms::youtube::invalidate_token_cache();
            }
            SecretKey::TiktokClientKey
            | SecretKey::TiktokClientSecret
            | SecretKey::TiktokRefreshToken => {
                crate::platforms::tiktok::invalidate_token_cache();
            }
            _ => {}
        }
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

        let _vlock = vault_rmw_lock()
            .lock()
            .map_err(|_| KanalCastError::Crypto("Secrets vault lock was poisoned.".into()))?;
        let mut map = Self::read_fallback_map_unlocked()?;
        if map.remove(key.env_name()).is_some() {
            Self::write_fallback_map_unlocked(&map)?;
        }
        Self::invalidate_oauth_caches_for_key(key);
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
        let _vlock = vault_rmw_lock()
            .lock()
            .map_err(|_| KanalCastError::Crypto("Secrets vault lock was poisoned.".into()))?;
        Self::read_fallback_map_unlocked()
    }

    fn read_fallback_map_unlocked() -> Result<HashMap<String, String>> {
        let path = Self::fallback_path()?;
        if !path.exists() {
            return Ok(HashMap::new());
        }
        let raw = Zeroizing::new(std::fs::read_to_string(&path)?);
        if raw.trim().is_empty() {
            return Ok(HashMap::new());
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(b64) = raw.trim().strip_prefix("KCDPAPI1:") {
                use base64::Engine;
                let cipher = base64::engine::general_purpose::STANDARD
                    .decode(b64.trim())
                    .map_err(|e| KanalCastError::Crypto(format!("Invalid DPAPI vault base64: {e}")))?;
                let plain = Zeroizing::new(win_dpapi::unprotect(&cipher)?);
                let text = Zeroizing::new(
                    String::from_utf8(plain.to_vec())
                        .map_err(|e| KanalCastError::Crypto(format!("Invalid DPAPI vault UTF-8: {e}")))?,
                );
                return serde_json::from_str(&text)
                    .map_err(|e| KanalCastError::Crypto(format!("Corrupted DPAPI vault JSON: {e}")));
            }
            let parsed: HashMap<String, String> = serde_json::from_str(&raw).map_err(|e| {
                KanalCastError::Crypto(format!(
                    "Corrupted local secrets vault (refusing to overwrite silently): {e}"
                ))
            })?;
            if !parsed.is_empty() {
                let _ = Self::write_fallback_map_unlocked(&parsed);
            }
            Ok(parsed)
        }
        #[cfg(not(target_os = "windows"))]
        {
            serde_json::from_str(&raw).map_err(|e| {
                KanalCastError::Crypto(format!(
                    "Corrupted local secrets vault (refusing to overwrite silently): {e}"
                ))
            })
        }
    }

    fn write_fallback_map_unlocked(map: &HashMap<String, String>) -> Result<()> {
        let path = Self::fallback_path()?;
        if map.is_empty() {
            if path.exists() {
                let _ = std::fs::remove_file(&path);
            }
            return Ok(());
        }
        let raw = Zeroizing::new(serde_json::to_string_pretty(map)?);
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

        let r2_ready = !cfg.r2_account_id.trim().is_empty()
            && !cfg.r2_bucket.trim().is_empty()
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
                configured: meta_client && !cfg.meta_ig_user_id.trim().is_empty(),
                has_token: meta_token,
                mode: "Graph v25.0 Reels (Direct Binary + R2 Cron)".into(),
                details: if cfg.meta_ig_user_id.trim().is_empty() {
                    "Set META_IG_USER_ID (R2 optional, cron only)".into()
                } else {
                    format!("IG Business ID: {}", cfg.meta_ig_user_id.trim())
                },
                expires_at: cfg.meta_token_expires_at.clone(),
                token_lifecycle: meta_lifecycle.clone(),
            },
            PlatformCredentialStatus {
                platform: "facebook".into(),
                configured: meta_client && !cfg.meta_page_id.trim().is_empty(),
                has_token: meta_token,
                mode: "Graph v25.0 Direct Upload + Native Schedule".into(),
                details: if cfg.meta_page_id.trim().is_empty() {
                    "Set META_PAGE_ID (no R2 needed)".into()
                } else {
                    format!("Page ID: {}", cfg.meta_page_id.trim())
                },
                expires_at: cfg.meta_token_expires_at.clone(),
                token_lifecycle: meta_lifecycle,
            },
            PlatformCredentialStatus {
                platform: "threads".into(),
                configured: th_client && !cfg.threads_user_id.trim().is_empty(),
                has_token: th_token,
                mode: "Threads API v1.0 (Text Direct / Video via R2)".into(),
                details: if cfg.threads_user_id.trim().is_empty() {
                    "Set THREADS_USER_ID (separate Meta Threads App)".into()
                } else {
                    format!("Threads User ID: {}", cfg.threads_user_id.trim())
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

