use crate::error::{KanalCastError, Result};
use regex::Regex;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

const APP_USER_AGENT: &str = concat!("KanalCast/", env!("CARGO_PKG_VERSION"));

static API_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static UPLOAD_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static DOWNLOAD_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// Shared HTTP client for standard JSON/OAuth/Analytics/LLM API requests.
/// Disables automatic redirects (`Policy::none()`) to prevent redirect-assisted SSRF and
/// cross-origin credential leakage.
pub fn api_client() -> reqwest::Client {
    API_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(APP_USER_AGENT)
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(60))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        })
        .clone()
}

/// Shared HTTP client for large direct media uploads (R2, YouTube, Meta, TikTok).
/// Disables automatic redirects so upload tokens and media bytes never follow untrusted 3xx hops.
pub fn upload_client() -> reqwest::Client {
    UPLOAD_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(APP_USER_AGENT)
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(1800))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        })
        .clone()
}

/// Dedicated HTTP client for pinned offline runtime/model downloads (GitHub Releases & HuggingFace).
/// Only follows HTTPS redirects targeting trusted release/CDN hosts.
pub fn download_client() -> reqwest::Client {
    const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
        "github.com",
        "githubusercontent.com",
        "huggingface.co",
        "hf.co",
    ];
    DOWNLOAD_CLIENT
        .get_or_init(|| {
            let policy = reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 5 {
                    return attempt.error("too many redirects");
                }
                let url = attempt.url();
                let ok_scheme = url.scheme() == "https";
                let ok_host = url
                    .host_str()
                    .map(|h| host_matches_any_suffix(h, ALLOWED_DOWNLOAD_HOSTS))
                    .unwrap_or(false);
                if ok_scheme && ok_host {
                    attempt.follow()
                } else {
                    attempt.error("blocked redirect to untrusted download host")
                }
            });
            reqwest::Client::builder()
                .user_agent(APP_USER_AGENT)
                .redirect(policy)
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(1800))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        })
        .clone()
}

/// Returns a dedicated `%TEMP%/kanalcast` directory so Tauri's `assetProtocol` scope can stay
/// strictly isolated from unrelated OS temporary files.
pub fn kanalcast_temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("kanalcast");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Returns true when `host` equals or is a subdomain of at least one entry in `allowed_suffixes`.
pub fn host_matches_any_suffix(host: &str, allowed_suffixes: &[&str]) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    let lower = lower.trim_end_matches('.');
    allowed_suffixes.iter().any(|suf| {
        let s = suf.to_ascii_lowercase();
        lower == s || lower.ends_with(&format!(".{s}"))
    })
}

/// Validates that `raw` is a clean `https://` URL with no userinfo and a host matching one of
/// `allowed_suffixes`.
pub fn validate_https_url_hosts(
    raw: &str,
    allowed_suffixes: &[&str],
    label: &str,
) -> Result<url::Url> {
    let parsed = url::Url::parse(raw.trim()).map_err(|_| {
        KanalCastError::Validation(format!("Invalid {label}: malformed URL."))
    })?;
    if parsed.scheme() != "https" {
        return Err(KanalCastError::Validation(format!(
            "Rejected {label}: only https:// URLs are allowed."
        )));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(KanalCastError::Validation(format!(
            "Rejected {label}: credentials in URL are not allowed."
        )));
    }
    let host = parsed.host_str().ok_or_else(|| {
        KanalCastError::Validation(format!("Rejected {label}: missing host."))
    })?;
    if !host_matches_any_suffix(host, allowed_suffixes) {
        return Err(KanalCastError::Validation(format!(
            "Rejected {label}: untrusted host '{host}'."
        )));
    }
    Ok(parsed)
}

fn is_forbidden_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            if v4.is_loopback() {
                return false;
            }
            let oct = v4.octets();
            let is_cgnat = oct[0] == 100 && (oct[1] & 0b1100_0000) == 64;
            v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || oct[0] == 0
                || is_cgnat
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return false;
            }
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_non_public_ip(IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            let is_ula = (segs[0] & 0xfe00) == 0xfc00;
            let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
            v6.is_unspecified() || v6.is_multicast() || is_ula || is_link_local
        }
    }
}

/// Strictly validates a user-configured AI/Whisper base URL:
/// - Must parse cleanly as `http://` (loopback only) or `https://`
/// - Must NOT include userinfo (`user:pass@`), query string (`?`), or fragment (`#`)
/// - Must NOT target private, link-local, or cloud metadata IP literals (e.g. `169.254.169.254`)
pub fn validate_outbound_api_base_url(raw: &str, label: &str) -> Result<url::Url> {
    let trimmed = raw.trim();
    let parsed = url::Url::parse(trimmed).map_err(|_| {
        KanalCastError::Config(format!("{label} is not a valid URL."))
    })?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(KanalCastError::Config(format!(
            "{label} must use http:// (localhost only) or https://."
        )));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(KanalCastError::Config(format!(
            "{label} cannot contain embedded username or password."
        )));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(KanalCastError::Config(format!(
            "{label} cannot contain query parameters or URL fragments."
        )));
    }
    let host = parsed.host_str().ok_or_else(|| {
        KanalCastError::Config(format!("{label} must include a valid host."))
    })?;
    let host_lower = host.to_ascii_lowercase();
    let is_loopback_host = matches!(host_lower.as_str(), "127.0.0.1" | "localhost" | "[::1]");
    if scheme == "http" && !is_loopback_host {
        return Err(KanalCastError::Config(format!(
            "Non-local {label} must use https:// to protect your API key."
        )));
    }
    let bare_host = host_lower.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare_host.parse::<IpAddr>() {
        if is_forbidden_non_public_ip(ip) {
            return Err(KanalCastError::Config(format!(
                "{label} cannot target private, link-local, or cloud metadata IP addresses."
            )));
        }
    }
    Ok(parsed)
}

/// Validates numeric platform object IDs (Meta Page ID, IG Business ID, Threads User ID, media IDs).
pub fn validate_numeric_id<'a>(raw: &'a str, label: &str) -> Result<&'a str> {
    let clean = raw.trim();
    if clean.is_empty() || clean.len() > 64 || !clean.bytes().all(|b| b.is_ascii_digit()) {
        return Err(KanalCastError::Validation(format!(
            "Invalid {label}: expected numeric ID."
        )));
    }
    Ok(clean)
}

/// Validates a Cloudflare R2 account ID (strict alphanumeric/hyphen label; blocks host injection).
pub fn validate_r2_account_id(raw: &str) -> Result<&str> {
    let clean = raw.trim();
    if clean.is_empty()
        || clean.len() > 64
        || clean.starts_with('-')
        || clean.ends_with('-')
        || !clean.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(KanalCastError::Config(
            "Invalid R2_ACCOUNT_ID: expected alphanumeric Cloudflare account ID.".into(),
        ));
    }
    Ok(clean)
}

/// Validates a Cloudflare R2 bucket name (S3/R2 DNS-safe lowercase label).
pub fn validate_r2_bucket(raw: &str) -> Result<&str> {
    let clean = raw.trim();
    if clean.len() < 3
        || clean.len() > 63
        || clean.starts_with('-')
        || clean.ends_with('-')
        || !clean
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(KanalCastError::Config(
            "Invalid R2_BUCKET: expected 3-63 lowercase letters, digits, or hyphens.".into(),
        ));
    }
    Ok(clean)
}

/// Formats a `reqwest::Error` while stripping any URL query string so sensitive query parameters
/// (e.g. `key`, `access_token`, `client_secret`) can never leak into UI toasts, logs, or SQLite.
pub fn format_reqwest_error(err: &reqwest::Error) -> String {
    let raw = err.to_string();
    let Some(url) = err.url() else {
        return sanitize_error_text(&raw, 400);
    };
    if url.query().is_none() {
        return sanitize_error_text(&raw, 400);
    }
    let mut redacted = url.clone();
    redacted.set_query(Some("[redacted]"));
    sanitize_error_text(&raw.replace(url.as_str(), redacted.as_str()), 400)
}

fn secret_query_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)(X-Amz-Signature|X-Amz-Credential|X-Amz-Security-Token|access_token|client_secret|refresh_token|fb_exchange_token|api_key|code_verifier)=[^&\s"'<>]+"#,
        )
        .unwrap()
    })
}

fn auth_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)\b(Bearer|OAuth)\s+[A-Za-z0-9._\-~+/=]{8,}"#).unwrap())
}

/// Redacts sensitive query params, R2 SigV4 signatures, and Bearer/OAuth tokens from arbitrary
/// error bodies before storing in SQLite, showing in UI toasts, or printing to CI logs.
pub fn sanitize_error_text(body: &str, max_chars: usize) -> String {
    let step1 = secret_query_re().replace_all(body.trim(), "$1=[redacted]");
    let step2 = auth_header_re().replace_all(&step1, "$1 [redacted]");
    step2.chars().take(max_chars).collect()
}

/// Builds a compact, redacted preview snippet from an HTTP error response body.
pub fn error_snippet(body: &str, max_chars: usize) -> String {
    sanitize_error_text(body, max_chars)
}

/// Extracts only safe diagnostic fields (`error`, `error_description`, `error.message`, `error.code`)
/// from an OAuth or JSON API error object so raw token payloads are never dumped into logs.
pub fn extract_safe_json_error(val: &serde_json::Value) -> String {
    let err_obj = &val["error"];
    if err_obj.is_object() {
        let code = err_obj["code"]
            .as_i64()
            .map(|c| c.to_string())
            .or_else(|| err_obj["code"].as_str().map(String::from))
            .unwrap_or_default();
        let msg = err_obj["message"]
            .as_str()
            .or_else(|| err_obj["error_user_msg"].as_str())
            .unwrap_or("API error");
        let combined = if code.is_empty() {
            msg.to_string()
        } else {
            format!("[{code}] {msg}")
        };
        return sanitize_error_text(&combined, 300);
    }
    let err_str = err_obj.as_str().unwrap_or("");
    let desc = val["error_description"]
        .as_str()
        .or_else(|| val["message"].as_str())
        .unwrap_or("");
    let combined = match (err_str.is_empty(), desc.is_empty()) {
        (false, false) => format!("{err_str}: {desc}"),
        (false, true) => err_str.to_string(),
        (true, false) => desc.to_string(),
        (true, true) => "Unexpected API response (missing required token/id field).".to_string(),
    };
    sanitize_error_text(&combined, 300)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_clients_initialize_cleanly() {
        let _ = api_client();
        let _ = upload_client();
        let _ = download_client();
    }

    #[test]
    fn sanitize_error_text_redacts_presigned_urls_and_tokens() {
        let raw = "Failed fetching https://acc.r2.cloudflarestorage.com/b/_media/a.mp4?X-Amz-Credential=AKIA123%2F2026&X-Amz-Signature=deadbeef123456&access_token=EAAGsecret Authorization: Bearer sk-1234567890abcdef";
        let clean = sanitize_error_text(raw, 400);
        assert!(!clean.contains("deadbeef123456"));
        assert!(!clean.contains("AKIA123"));
        assert!(!clean.contains("EAAGsecret"));
        assert!(!clean.contains("sk-1234567890abcdef"));
        assert!(clean.contains("X-Amz-Signature=[redacted]"));
        assert!(clean.contains("Bearer [redacted]"));
    }

    #[test]
    fn outbound_api_url_blocks_metadata_ip_and_userinfo() {
        assert!(validate_outbound_api_base_url("https://api.openai.com/v1", "LLM").is_ok());
        assert!(validate_outbound_api_base_url("http://127.0.0.1:11434/v1", "LLM").is_ok());
        assert!(validate_outbound_api_base_url("https://169.254.169.254/latest", "LLM").is_err());
        assert!(validate_outbound_api_base_url("https://10.0.0.5/v1", "LLM").is_err());
        assert!(validate_outbound_api_base_url("https://user:pass@api.openai.com/v1", "LLM").is_err());
        assert!(validate_outbound_api_base_url("https://evil.com/v1#frag", "LLM").is_err());
        assert!(validate_outbound_api_base_url("http://evil.com/v1", "LLM").is_err());
    }

    #[test]
    fn r2_and_numeric_id_validators_block_injection() {
        assert!(validate_r2_account_id("abcdef1234567890").is_ok());
        assert!(validate_r2_account_id("evil.com/path#").is_err());
        assert!(validate_r2_bucket("kanalcast-staging").is_ok());
        assert!(validate_r2_bucket("../escape").is_err());
        assert!(validate_numeric_id("123456789012345", "META_PAGE_ID").is_ok());
        assert!(validate_numeric_id("12345/me?fields=token", "META_PAGE_ID").is_err());
    }
}
