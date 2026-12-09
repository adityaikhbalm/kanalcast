use crate::error::{KanalCastError, Result};
use regex::Regex;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const APP_USER_AGENT: &str = concat!("KanalCast/", env!("CARGO_PKG_VERSION"));

static API_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static UPLOAD_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static DOWNLOAD_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// Custom DNS resolver that enforces SSRF protections at resolution time:
/// non-loopback hostnames must only resolve to globally routable public IPs.
struct SafeDnsResolver;

impl Resolve for SafeDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let allow_loopback = is_explicit_loopback_host(&host);
            let resolved: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?
                .collect();
            let filtered: Vec<SocketAddr> = resolved
                .into_iter()
                .filter(|sa| {
                    let ip = sa.ip();
                    if is_loopback_ip(ip) {
                        allow_loopback
                    } else {
                        !is_forbidden_non_public_ip(ip)
                    }
                })
                .collect();
            if filtered.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("Blocked connection to non-public IP resolved for host '{host}'."),
                )) as Box<dyn std::error::Error + Send + Sync>);
            }
            let addrs: Addrs = Box::new(filtered.into_iter());
            Ok(addrs)
        })
    }
}

/// Shared HTTP client for standard JSON/OAuth/Analytics/LLM API requests.
/// Disables automatic redirects (`Policy::none()`) and enforces DNS-level SSRF filtering.
pub fn api_client() -> reqwest::Client {
    API_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(APP_USER_AGENT)
                .dns_resolver(Arc::new(SafeDnsResolver))
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(60))
                .build()
                .expect("failed to build hardened API HTTP client")
        })
        .clone()
}

/// Shared HTTP client for large direct media uploads (R2, YouTube, Meta, TikTok).
/// Disables automatic redirects and enforces DNS-level SSRF filtering.
pub fn upload_client() -> reqwest::Client {
    UPLOAD_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(APP_USER_AGENT)
                .dns_resolver(Arc::new(SafeDnsResolver))
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(120))
                .timeout(Duration::from_secs(1800))
                .build()
                .expect("failed to build hardened upload HTTP client")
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
                .dns_resolver(Arc::new(SafeDnsResolver))
                .redirect(policy)
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(90))
                .timeout(Duration::from_secs(1800))
                .build()
                .expect("failed to build hardened download HTTP client")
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

/// Returns an isolated `%TEMP%/kanalcast-backup` directory completely outside Tauri's
/// `$TEMP/kanalcast/**` `assetProtocol` scope so staged SQLite backup snapshots are never exposed.
pub fn kanalcast_backup_temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("kanalcast-backup");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Streams an HTTP response body into memory with an explicit hard byte ceiling to prevent OOM
/// from misconfigured custom LLM/Whisper/storage endpoints.
pub async fn read_response_bytes_capped(
    mut resp: reqwest::Response,
    max_bytes: usize,
    label: &str,
) -> Result<Vec<u8>> {
    if let Some(cl) = resp.content_length() {
        if cl > max_bytes as u64 {
            return Err(KanalCastError::PlatformApi {
                platform: label.to_string(),
                message: format!(
                    "{label} response exceeds safety size limit ({cl} > {max_bytes} bytes)."
                ),
            });
        }
    }
    let cap = resp
        .content_length()
        .map(|n| (n as usize).min(max_bytes))
        .unwrap_or(0);
    let mut out = Vec::with_capacity(cap);
    while let Some(chunk) = resp.chunk().await? {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(KanalCastError::PlatformApi {
                platform: label.to_string(),
                message: format!("{label} response exceeded safety size limit ({max_bytes} bytes)."),
            });
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub async fn read_response_text_capped(
    resp: reqwest::Response,
    max_bytes: usize,
    label: &str,
) -> Result<String> {
    let bytes = read_response_bytes_capped(resp, max_bytes, label).await?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads an HTTP response body with a hard byte cap while preserving HTTP status code and headers
/// (e.g. `Retry-After`) so callers never lose rate-limit or error context on JSON decode failures.
pub async fn read_response_json_capped(
    resp: reqwest::Response,
    max_bytes: usize,
    label: &str,
) -> Result<(
    reqwest::StatusCode,
    reqwest::header::HeaderMap,
    String,
    serde_json::Value,
)> {
    let status = resp.status();
    let headers = resp.headers().clone();
    let text = read_response_text_capped(resp, max_bytes, label).await?;
    let json = serde_json::from_str::<serde_json::Value>(&text).unwrap_or_default();
    Ok((status, headers, text, json))
}

/// Formats an optional ` (Retry-After: Ns)` suffix from response headers for error taxonomy.
pub fn format_retry_after_suffix(headers: &reqwest::header::HeaderMap) -> String {
    match parse_retry_after_secs(headers, 3600) {
        Some(secs) => format!(" (Retry-After: {secs}s)"),
        None => String::new(),
    }
}

/// Redacts OS user home directory paths (`C:\Users\<name>`, `/Users/<name>`, `/home/<name>`).
pub fn redact_local_paths(text: &str) -> String {
    os_home_path_re()
        .replace_all(text, "[user-home]")
        .into_owned()
}

/// Parses an HTTP `Retry-After` header (delta-seconds or RFC 2822 HTTP-date) clamped to `max_secs`.
pub fn parse_retry_after_secs(headers: &reqwest::header::HeaderMap, max_secs: u64) -> Option<u64> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(secs) = raw.parse::<u64>() {
        return Some(secs.clamp(1, max_secs));
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(raw) {
        let delta = (dt.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_seconds();
        if delta > 0 {
            return Some((delta as u64).clamp(1, max_secs));
        }
    }
    None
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

fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().map(|v4| v4.is_loopback()).unwrap_or(false)
        }
    }
}

/// Returns true only for explicit loopback hostnames allowed for local AI/Whisper endpoints
/// (`localhost`, `127.0.0.1`, `[::1]` / `::1`, normalizing trailing DNS dot).
pub fn is_explicit_loopback_host(host: &str) -> bool {
    let norm = host
        .trim()
        .to_ascii_lowercase()
        .trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    matches!(norm.as_str(), "localhost" | "127.0.0.1" | "::1")
}

/// Returns true when `url_str` parses cleanly and targets any loopback host or loopback IP
/// (including `127.0.0.0/8`, `::1`, IPv4-mapped `::ffff:127.x.x.x`, or `localhost.`).
pub fn is_localhost_url(url_str: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url_str.trim()) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let norm = host
        .trim()
        .to_ascii_lowercase()
        .trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if norm == "localhost" {
        return true;
    }
    norm.parse::<IpAddr>().map(is_loopback_ip).unwrap_or(false)
}

fn is_forbidden_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            if v4.is_loopback() {
                return false;
            }
            let oct = v4.octets();
            let is_cgnat = oct[0] == 100 && (oct[1] & 0b1100_0000) == 64;
            let is_benchmarking = oct[0] == 198 && (oct[1] == 18 || oct[1] == 19);
            let is_reserved = oct[0] >= 240;
            v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || oct[0] == 0
                || is_cgnat
                || is_benchmarking
                || is_reserved
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return false;
            }
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_non_public_ip(IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            // Default-deny IPv6: permit ONLY global unicast (`2000::/3`), excluding
            // special-purpose sub-blocks (Teredo, benchmarking, ORCHID, documentation, 6to4).
            let is_global_unicast = (segs[0] & 0xe000) == 0x2000;
            let is_teredo = segs[0] == 0x2001 && segs[1] == 0x0000;
            let is_benchmarking = segs[0] == 0x2001 && segs[1] == 0x0002 && segs[2] == 0x0000;
            let is_orchid = segs[0] == 0x2001 && (segs[1] & 0xfff0) == 0x0010;
            let is_docs = segs[0] == 0x2001 && segs[1] == 0x0db8;
            let is_6to4 = segs[0] == 0x2002;
            !is_global_unicast
                || is_teredo
                || is_benchmarking
                || is_orchid
                || is_docs
                || is_6to4
        }
    }
}

/// Validates a public `https://` media/cover URL (permits query parameters for signed CDNs
/// while rejecting userinfo, fragments, localhost, loopback, and private/metadata IPs).
pub fn validate_public_https_url(raw: &str, label: &str) -> Result<url::Url> {
    let trimmed = raw.trim();
    let parsed = url::Url::parse(trimmed).map_err(|_| {
        KanalCastError::Validation(format!("Invalid {label}: malformed URL."))
    })?;
    if parsed.scheme() != "https" {
        return Err(KanalCastError::Validation(format!(
            "Rejected {label}: must use https://."
        )));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(KanalCastError::Validation(format!(
            "Rejected {label}: credentials in URL are not allowed."
        )));
    }
    if parsed.fragment().is_some() {
        return Err(KanalCastError::Validation(format!(
            "Rejected {label}: URL fragments (#) are not allowed."
        )));
    }
    let host = parsed.host_str().ok_or_else(|| {
        KanalCastError::Validation(format!("Rejected {label}: missing host."))
    })?;
    let bare = host
        .trim()
        .to_ascii_lowercase()
        .trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if bare == "localhost" {
        return Err(KanalCastError::Validation(format!(
            "Rejected {label}: localhost URLs are not allowed."
        )));
    }
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_loopback_ip(ip) || is_forbidden_non_public_ip(ip) {
            return Err(KanalCastError::Validation(format!(
                "Rejected {label}: non-public or loopback IP addresses are not allowed."
            )));
        }
    }
    Ok(parsed)
}

/// Strictly validates a user-configured AI/Whisper base URL:
/// - Must parse cleanly as `http://` (strict loopback only) or `https://`
/// - Must NOT include userinfo (`user:pass@`), query string (`?`), or fragment (`#`)
/// - Must NOT target private, link-local, non-canonical loopback (`127.0.0.2`), or cloud metadata IP literals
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
    let is_loopback_host = is_explicit_loopback_host(host);
    if scheme == "http" && !is_loopback_host {
        return Err(KanalCastError::Config(format!(
            "Non-local {label} must use https:// to protect your API key."
        )));
    }
    let bare_host = host
        .trim()
        .to_ascii_lowercase()
        .trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if let Ok(ip) = bare_host.parse::<IpAddr>() {
        if is_loopback_ip(ip) {
            if !is_loopback_host {
                return Err(KanalCastError::Config(format!(
                    "{label} must use canonical localhost, 127.0.0.1, or [::1] for local endpoints."
                )));
            }
        } else if is_forbidden_non_public_ip(ip) {
            return Err(KanalCastError::Config(format!(
                "{label} cannot target private, link-local, or cloud metadata IP addresses."
            )));
        }
    }
    Ok(parsed)
}

/// Strictly validates a user-registered OAuth HTTPS Redirect URI (Meta, Threads, TikTok).
pub fn validate_https_redirect_uri(raw: &str) -> Result<url::Url> {
    let trimmed = raw.trim();
    let parsed = url::Url::parse(trimmed).map_err(|_| {
        KanalCastError::Validation("Invalid HTTPS Redirect URI: malformed URL.".into())
    })?;
    if parsed.scheme() != "https" {
        return Err(KanalCastError::Validation(
            "HTTPS Redirect URI must start with https://.".into(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(KanalCastError::Validation(
            "HTTPS Redirect URI cannot contain embedded credentials.".into(),
        ));
    }
    if parsed.fragment().is_some() {
        return Err(KanalCastError::Validation(
            "HTTPS Redirect URI cannot contain URL fragments (#).".into(),
        ));
    }
    let host = parsed.host_str().ok_or_else(|| {
        KanalCastError::Validation("HTTPS Redirect URI must include a valid domain host.".into())
    })?;
    let bare = host
        .trim()
        .to_ascii_lowercase()
        .trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if bare == "localhost" {
        return Err(KanalCastError::Validation(
            "HTTPS Redirect URI cannot use localhost; use your registered public HTTPS domain."
                .into(),
        ));
    }
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_loopback_ip(ip) || is_forbidden_non_public_ip(ip) {
            return Err(KanalCastError::Validation(
                "HTTPS Redirect URI cannot target loopback or private IP addresses.".into(),
            ));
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
            r#"(?i)(X-Amz-Signature|X-Amz-Credential|X-Amz-Security-Token|Signature|access_token|client_secret|refresh_token|fb_exchange_token|api_key|code_verifier|token|secret|password|key|code)=[^&\s"'<>,]+"#,
        )
        .expect("valid static secret query regex")
    })
}

fn auth_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(Bearer|Basic|OAuth|x-api-key|x-goog-api-key)(?:\s+|[:=]\s*)[A-Za-z0-9._\-~+/=,*]{8,}|\b(AWS4-HMAC-SHA256)\s+[^\r\n"']+"#,
        )
        .expect("valid static auth header regex")
    })
}

fn json_secret_field_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)("(?:access_token|refresh_token|client_secret|api_key|app_secret|secret_access_key|fb_exchange_token|code_verifier|password|webhook_url)"\s*:\s*")[^"]+(")"#,
        )
        .expect("valid static json secret regex")
    })
}

fn provider_key_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"\b(?:sk-(?:ant-|proj-|airo-)?[A-Za-z0-9_*\-]{8,}|AIza[A-Za-z0-9_\-]{12,}|gsk_[A-Za-z0-9_\-]{12,}|AKIA[0-9A-Z]{16}|EAA[A-Za-z0-9]{16,}|(?:TH|IG)[A-Za-z0-9_\-]{16,}|ya29\.[A-Za-z0-9._\-]{12,}|1//0[A-Za-z0-9._\-]{12,}|act\.[A-Za-z0-9._\-]{12,}|rft\.[A-Za-z0-9._\-]{12,})"#)
            .expect("valid static provider key regex")
    })
}

fn webhook_secret_path_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)(https?://(?:discord\.com|discordapp\.com)/api/webhooks/)\S+|(https?://hooks\.slack\.com/services/)\S+|(https?://api\.telegram\.org/)bot[0-9]+:[A-Za-z0-9_\-]+"#,
        )
        .expect("valid static webhook regex")
    })
}

fn os_home_path_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)(?:[A-Z]:\\Users\\[^\\/:*?"<>|\s]+|/(?:Users|home)/[^/\s]+)"#)
            .expect("valid static home path regex")
    })
}

/// Redacts sensitive query params, R2 SigV4 signatures, auth headers, JSON secret fields,
/// webhook URLs, local OS user home paths, and echoed provider key prefixes before storing in
/// SQLite, showing in UI toasts, or printing to CI logs.
pub fn sanitize_error_text(body: &str, max_chars: usize) -> String {
    let step1 = webhook_secret_path_re().replace_all(body.trim(), "$1$2$3[redacted-webhook]");
    let step2 = secret_query_re().replace_all(&step1, "$1=[redacted]");
    let step3 = auth_header_re().replace_all(&step2, "$1$2 [redacted]");
    let step4 = json_secret_field_re().replace_all(&step3, "${1}[redacted]${2}");
    let step5 = provider_key_prefix_re().replace_all(&step4, "[redacted-key]");
    let step6 = os_home_path_re().replace_all(&step5, "[user-home]");
    step6.chars().take(max_chars).collect()
}

/// Builds a compact, redacted preview snippet from an HTTP error response body.
pub fn error_snippet(body: &str, max_chars: usize) -> String {
    sanitize_error_text(body, max_chars)
}

/// Extracts safe diagnostic fields (`error.code`, `error_subcode`, `error_user_title`,
/// `error_user_msg`, YouTube `errors[0].reason`, or Meta container `status`) so raw token payloads
/// are never dumped into logs.
pub fn extract_safe_json_error(val: &serde_json::Value) -> String {
    let err_obj = &val["error"];
    if err_obj.is_object() {
        let code = err_obj["code"]
            .as_i64()
            .map(|c| c.to_string())
            .or_else(|| err_obj["code"].as_str().map(String::from))
            .unwrap_or_default();
        let subcode = err_obj["error_subcode"]
            .as_i64()
            .map(|c| c.to_string())
            .or_else(|| err_obj["error_subcode"].as_str().map(String::from))
            .unwrap_or_default();
        let yt_reason = err_obj["errors"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|first| first["reason"].as_str())
            .unwrap_or("")
            .trim();
        let msg = err_obj["message"]
            .as_str()
            .or_else(|| err_obj["error_user_msg"].as_str())
            .unwrap_or("API error")
            .trim();
        let user_title = err_obj["error_user_title"].as_str().unwrap_or("").trim();
        let user_msg = err_obj["error_user_msg"].as_str().unwrap_or("").trim();

        let mut tag_parts = Vec::new();
        if !code.is_empty() {
            tag_parts.push(code);
        }
        if !subcode.is_empty() {
            tag_parts.push(format!("sub:{subcode}"));
        }
        if !yt_reason.is_empty() {
            tag_parts.push(yt_reason.to_string());
        }

        let mut combined = if tag_parts.is_empty() {
            msg.to_string()
        } else {
            format!("[{}] {}", tag_parts.join("/"), msg)
        };

        let extra_user = match (!user_title.is_empty(), !user_msg.is_empty() && user_msg != msg) {
            (true, true) => format!("{user_title}: {user_msg}"),
            (true, false) => user_title.to_string(),
            (false, true) => user_msg.to_string(),
            (false, false) => String::new(),
        };
        if !extra_user.is_empty() {
            combined.push_str(&format!(" ({extra_user})"));
        }

        return sanitize_error_text(&combined, 320);
    }
    let err_str = err_obj.as_str().unwrap_or("");
    let desc = val["error_description"]
        .as_str()
        .or_else(|| val["message"].as_str())
        .or_else(|| val["status"].as_str())
        .unwrap_or("");
    let combined = match (err_str.is_empty(), desc.is_empty()) {
        (false, false) => format!("{err_str}: {desc}"),
        (false, true) => err_str.to_string(),
        (true, false) => desc.to_string(),
        (true, true) => "Unexpected API response (missing required token/id field).".to_string(),
    };
    sanitize_error_text(&combined, 320)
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
        let fake_sig = format!("{}{}", "deadbeef", "123456");
        let fake_cred = format!("{}{}", "AKIA", "123");
        let fake_eaag = format!("{}{}", "EAAG", "secret");
        let fake_sk = format!("{}-{}", "sk", "1234567890abcdef");
        let fake_oauth = format!("{}{}", "secretToken", "123456");
        let fake_cs = format!("{}{}", "my", "secret");
        let fake_th = format!("{}{}", "THabc", "123456");
        let fake_airo = format!("{}-{}-{}", "sk", "airo", "1234567890Ikfr");
        let fake_super = format!("{}{}", "supersecret", "99");

        let raw = format!(
            "Failed fetching https://acc.r2.cloudflarestorage.com/b/_media/a.mp4?X-Amz-Credential={fake_cred}%2F2026&X-Amz-Signature={fake_sig}&access_token={fake_eaag} Authorization: Bearer {fake_sk} OAuth {fake_oauth} https://graph.threads.net/access_token?grant_type=th_exchange_token&client_secret={fake_cs}&access_token={fake_th} {{\"error\":{{\"message\":\"Incorrect API key provided: {fake_airo}\",\"type\":\"OAuthException\",\"client_secret\":\"{fake_super}\"}}}}"
        );
        let clean = sanitize_error_text(&raw, 700);
        assert!(!clean.contains(&fake_sig));
        assert!(!clean.contains(&fake_cred));
        assert!(!clean.contains(&fake_eaag));
        assert!(!clean.contains(&fake_sk));
        assert!(!clean.contains(&fake_airo));
        assert!(!clean.contains(&fake_oauth));
        assert!(!clean.contains(&fake_cs));
        assert!(!clean.contains(&fake_th));
        assert!(!clean.contains(&fake_super));
        assert!(clean.contains("X-Amz-Signature=[redacted]"));
        assert!(clean.contains("Bearer [redacted]"));
        assert!(clean.contains("OAuth [redacted]"));
        assert!(clean.contains("OAuthException"));
        assert!(clean.contains("client_secret=[redacted]"));
        assert!(clean.contains("access_token=[redacted]"));
        assert!(clean.contains("[redacted-key]"));
    }

    #[test]
    fn outbound_api_url_blocks_metadata_ip_and_userinfo() {
        assert!(validate_outbound_api_base_url("https://api.openai.com/v1", "LLM").is_ok());
        assert!(validate_outbound_api_base_url("http://127.0.0.1:11434/v1", "LLM").is_ok());
        assert!(validate_outbound_api_base_url("https://169.254.169.254/latest", "LLM").is_err());
        assert!(validate_outbound_api_base_url("https://10.0.0.5/v1", "LLM").is_err());
        assert!(validate_outbound_api_base_url("https://127.0.0.2/v1", "LLM").is_err());
        assert!(validate_outbound_api_base_url("https://[::ffff:127.0.0.1]/v1", "LLM").is_err());
        assert!(validate_outbound_api_base_url("https://198.18.0.1/v1", "LLM").is_err());
        assert!(validate_outbound_api_base_url("https://user:pass@api.openai.com/v1", "LLM").is_err());
        assert!(validate_outbound_api_base_url("https://evil.com/v1#frag", "LLM").is_err());
        assert!(validate_outbound_api_base_url("http://evil.com/v1", "LLM").is_err());
        assert!(is_localhost_url("http://localhost.:11434/v1"));
        assert!(is_localhost_url("https://127.0.0.2/v1"));
        assert!(validate_https_redirect_uri("https://example.com/callback.html").is_ok());
        assert!(validate_https_redirect_uri("http://example.com/callback.html").is_err());
        assert!(validate_https_redirect_uri("https://localhost/callback.html").is_err());
        assert!(validate_https_redirect_uri("https://user:pass@example.com/callback.html").is_err());
    }

    #[test]
    fn r2_and_numeric_id_validators_block_injection() {
        assert!(validate_r2_account_id("abcdef1234567890").is_ok());
        assert!(validate_r2_account_id("evil.com/path#").is_err());
        assert!(validate_r2_bucket("kanalcast-staging").is_ok());
        assert!(validate_r2_bucket("../escape").is_err());
        assert!(validate_numeric_id("123456789012345", "META_PAGE_ID").is_ok());
        assert!(validate_numeric_id("12345/me?fields=token", "META_PAGE_ID").is_err());
        assert!(validate_public_https_url("https://cdn.example.com/cover.jpg?sig=abc", "cover").is_ok());
        assert!(validate_public_https_url("https://169.254.169.254/latest", "cover").is_err());
    }

    #[test]
    fn extract_safe_json_error_includes_subcode_reason_and_status() {
        let meta_val = serde_json::json!({
            "error": {
                "code": 190,
                "error_subcode": 463,
                "message": "Error validating access token",
                "error_user_title": "Session Expired",
                "error_user_msg": "Please reconnect your Meta account."
            }
        });
        let meta_msg = extract_safe_json_error(&meta_val);
        assert!(meta_msg.contains("190"));
        assert!(meta_msg.contains("sub:463"));
        assert!(meta_msg.contains("Session Expired"));
        assert!(meta_msg.contains("Please reconnect your Meta account."));

        let yt_val = serde_json::json!({
            "error": {
                "code": 403,
                "message": "The request cannot be completed because you have exceeded your quota.",
                "errors": [{ "reason": "quotaExceeded" }]
            }
        });
        let yt_msg = extract_safe_json_error(&yt_val);
        assert!(yt_msg.contains("403/quotaExceeded"));

        let container_val = serde_json::json!({
            "status_code": "ERROR",
            "status": "Error: Uploaded video codec is unsupported."
        });
        assert!(extract_safe_json_error(&container_val).contains("codec is unsupported"));
    }

    #[test]
    fn sanitize_error_text_redacts_oauth_provider_tokens_and_verifiers() {
        let fake_g_access = format!("{}.{}", "ya29", "a0AfB_exampleToken123456");
        let fake_g_refresh = format!("{}//{}", "1", "0g_exampleRefresh987654");
        let fake_tt_access = format!("{}.{}", "act", "exampleTiktokAccess12345");
        let fake_tt_refresh = format!("{}.{}", "rft", "exampleTiktokRefresh1234");
        let raw = format!(
            "{{\"fb_exchange_token\":\"fbsec123\",\"code_verifier\":\"pkce999\"}} {fake_g_access} {fake_g_refresh} {fake_tt_access} {fake_tt_refresh}"
        );
        let clean = sanitize_error_text(&raw, 400);
        assert!(!clean.contains("fbsec123"));
        assert!(!clean.contains("pkce999"));
        assert!(!clean.contains("exampleToken123456"));
        assert!(!clean.contains("exampleRefresh987654"));
        assert!(!clean.contains("exampleTiktokAccess12345"));
        assert!(!clean.contains("exampleTiktokRefresh1234"));
    }

    #[test]
    fn sanitize_error_text_redacts_threads_ig_tokens_and_sigv4_headers() {
        let fake_th = format!("{}{}", "TH", "AAQ1234567890abcdefXYZ");
        let fake_ig = format!("{}{}", "IG", "AAW9876543210fedcbaQRS");
        let sig_hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let raw = format!(
            "Authorization: AWS4-HMAC-SHA256 Credential=AKIA12345678/20261208/auto/s3/aws4_request, SignedHeaders=host, Signature={sig_hex}\n{fake_th} {fake_ig}"
        );
        let clean = sanitize_error_text(&raw, 400);
        assert!(!clean.contains(sig_hex));
        assert!(!clean.contains("AKIA12345678"));
        assert!(!clean.contains("AAQ1234567890abcdefXYZ"));
        assert!(!clean.contains("AAW9876543210fedcbaQRS"));
    }

    #[test]
    fn ipv6_ssrf_allowlist_blocks_non_global_ranges() {
        let parse = |s: &str| s.parse::<IpAddr>().unwrap();
        assert!(is_forbidden_non_public_ip(parse("fec0::1")));
        assert!(is_forbidden_non_public_ip(parse("100::1")));
        assert!(is_forbidden_non_public_ip(parse("64:ff9b:1::1")));
        assert!(is_forbidden_non_public_ip(parse("2001:0::1")));
        assert!(is_forbidden_non_public_ip(parse("2002:7f00:0001::1")));
        assert!(is_forbidden_non_public_ip(parse("2001:db8::1")));
        assert!(!is_forbidden_non_public_ip(parse("2606:4700:4700::1111")));
    }

    #[test]
    fn sanitize_error_text_redacts_webhooks_basic_auth_and_akia() {
        let raw = "POST https://discord.com/api/webhooks/123456/secretToken99 failed; \
                   https://hooks.slack.com/services/T1/B2/SECRET3; \
                   https://api.telegram.org/bot12345:AAbbCCddEE/sendMessage?chat_id=1; \
                   Authorization: Basic dXNlcjpwYXNzMTIzNDU2; AKIAIOSFODNN7EXAMPLE";
        let clean = sanitize_error_text(raw, 600);
        assert!(!clean.contains("secretToken99"));
        assert!(!clean.contains("SECRET3"));
        assert!(!clean.contains("AAbbCCddEE"));
        assert!(!clean.contains("dXNlcjpwYXNzMTIzNDU2"));
        assert!(!clean.contains("AKIAIOSFODNN7EXAMPLE"));
    }
}
