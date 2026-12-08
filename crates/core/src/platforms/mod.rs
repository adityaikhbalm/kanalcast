pub mod meta;
pub mod threads;
pub mod tiktok;
pub mod youtube;

use crate::config::data_dir;
use crate::error::{KanalCastError, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Parses RFC3339 timestamps as well as Meta Graph / Threads ISO-8601 timestamps that use
/// numeric offsets without a colon (`+0000` / `-0700`).
pub(crate) fn parse_platform_timestamp(raw: &str) -> Option<DateTime<Utc>> {
    let clean = raw.trim();
    if clean.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(clean) {
        return Some(dt.with_timezone(&Utc));
    }
    if let Ok(dt) = DateTime::parse_from_str(clean, "%Y-%m-%dT%H:%M:%S%z") {
        return Some(dt.with_timezone(&Utc));
    }
    if let Ok(dt) = DateTime::parse_from_str(clean, "%Y-%m-%dT%H:%M:%S%.f%z") {
        return Some(dt.with_timezone(&Utc));
    }
    None
}

/// Constant-time comparison via fixed-length SHA-256 digests so OAuth `state` comparison
/// never leaks length or prefix timing.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let da = Sha256::digest(a.as_bytes());
    let db = Sha256::digest(b.as_bytes());
    let mut diff = 0u8;
    for (x, y) in da.iter().zip(db.iter()) {
        diff |= x ^ y;
    }
    diff == 0 && a.len() == b.len()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingCliOAuthState {
    pub provider: String,
    pub redirect_uri: String,
    pub state: String,
    pub verifier: Option<String>,
    pub expires_at: DateTime<Utc>,
}

/// Persists short-lived (10 min) pending CLI OAuth state/verifier so 2-step HTTPS CLI logins
/// strictly enforce CSRF `state` validation without exposing PKCE verifiers on stdout/argv.
pub fn save_cli_oauth_state(
    provider: &str,
    redirect_uri: &str,
    state: &str,
    verifier: Option<String>,
) -> Result<()> {
    let path = data_dir()?.join("oauth_pending.json");
    let rec = PendingCliOAuthState {
        provider: provider.to_string(),
        redirect_uri: redirect_uri.to_string(),
        state: state.to_string(),
        verifier,
        expires_at: Utc::now() + Duration::minutes(10),
    };
    let raw = serde_json::to_string_pretty(&rec)?;
    let bytes = crate::config::seal_local_text(&raw)?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        f.write_all(&bytes)?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&path, &bytes)?;
    }
    Ok(())
}

/// Reads any unexpired pending CLI OAuth state for `provider` WITHOUT deleting it first,
/// so a failed/forged CSRF attempt cannot consume the pending file and bypass checks.
pub fn peek_cli_oauth_state(provider: &str) -> Option<PendingCliOAuthState> {
    let path = data_dir().ok()?.join("oauth_pending.json");
    let raw = std::fs::read_to_string(&path).ok()?;
    let decoded = crate::config::open_local_text(&raw).ok()?;
    let rec: PendingCliOAuthState = serde_json::from_str(&decoded).ok()?;
    if Utc::now() > rec.expires_at {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    if rec.provider != provider {
        return None;
    }
    Some(rec)
}

/// Deletes the pending CLI OAuth state file after CSRF `state` verification succeeds.
pub fn clear_cli_oauth_state() {
    if let Ok(dir) = data_dir() {
        let _ = std::fs::remove_file(dir.join("oauth_pending.json"));
    }
}

/// Consumes and deletes any unexpired pending CLI OAuth state for `provider`.
pub fn take_cli_oauth_state(provider: &str) -> Option<PendingCliOAuthState> {
    let rec = peek_cli_oauth_state(provider)?;
    clear_cli_oauth_state();
    Some(rec)
}

/// Generates an RFC 7636 PKCE `(code_verifier, code_challenge, state)` tuple (Base64URL S256).
pub fn generate_pkce() -> (String, String, String) {
    let mut verifier_bytes = [0u8; 32];
    let mut state_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut verifier_bytes);
    rand::thread_rng().fill_bytes(&mut state_bytes);

    let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = URL_SAFE_NO_PAD.encode(state_bytes);
    (verifier, challenge, state)
}

/// Generates a TikTok OAuth v2 PKCE `(code_verifier, code_challenge, state)` tuple.
/// TikTok Desktop/Mobile OAuth v2 requires lowercase hexadecimal SHA-256 (`code_challenge_method=S256`)
/// instead of RFC 7636 Base64URL.
pub fn generate_pkce_hex() -> (String, String, String) {
    let mut verifier_bytes = [0u8; 32];
    let mut state_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut verifier_bytes);
    rand::thread_rng().fill_bytes(&mut state_bytes);

    let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge = hex::encode(Sha256::digest(verifier.as_bytes()));
    let state = URL_SAFE_NO_PAD.encode(state_bytes);
    (verifier, challenge, state)
}

/// Extracts an OAuth `state` parameter when the user pasted a full callback URL or query string.
/// Returns `None` when a bare authorization code (without query parameters) was pasted.
pub fn extract_oauth_state(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches("#_").trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        return parsed
            .query_pairs()
            .find(|(k, _)| k == "state")
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty());
    }
    if trimmed.contains("state=") {
        let candidate = if trimmed.starts_with('?') {
            format!("https://placeholder.local/callback{trimmed}")
        } else {
            format!(
                "https://placeholder.local/callback?{}",
                trimmed.trim_start_matches('&')
            )
        };
        if let Ok(parsed) = url::Url::parse(&candidate) {
            return parsed
                .query_pairs()
                .find(|(k, _)| k == "state")
                .map(|(_, v)| v.trim().to_string())
                .filter(|v| !v.is_empty());
        }
    }
    None
}

/// Extracts an OAuth `code` from either a full redirected callback URL,
/// a query string (`?code=...`), or a raw authorization code (also stripping Meta's trailing `#_`).
pub fn extract_oauth_code(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches("#_").trim();
    if trimmed.is_empty() {
        return String::new();
    }

    if let Ok(parsed) = url::Url::parse(trimmed) {
        if let Some((_, val)) = parsed.query_pairs().find(|(k, _)| k == "code") {
            return val.trim().trim_end_matches("#_").to_string();
        }
    }

    if trimmed.contains("code=") {
        let candidate = if trimmed.starts_with('?') {
            format!("https://placeholder.local/callback{trimmed}")
        } else {
            format!("https://placeholder.local/callback?{}", trimmed.trim_start_matches('&'))
        };
        if let Ok(parsed) = url::Url::parse(&candidate) {
            if let Some((_, val)) = parsed.query_pairs().find(|(k, _)| k == "code") {
                return val.trim().trim_end_matches("#_").to_string();
            }
        }
    }

    trimmed.to_string()
}

/// Binds a local HTTP callback listener (`127.0.0.1:{port}`) prior to launching the browser
/// so fast redirects never race against socket startup.
pub async fn bind_oauth_listener(port: u16) -> Result<tokio::net::TcpListener> {
    tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| KanalCastError::Config(format!("Failed to bind localhost:{port}: {e}")))
}

/// Waits on an already-bound localhost listener until a callback containing `code` or `error`
/// arrives, ignoring stray browser requests such as `/favicon.ico`. Supports optional cancellation.
pub async fn accept_oauth_code(
    listener: tokio::net::TcpListener,
    port: u16,
    expected_state: &str,
    cancel: Option<tokio::sync::oneshot::Receiver<()>>,
) -> Result<String> {
    accept_oauth_code_for_path(listener, port, expected_state, None, cancel).await
}

/// Hardened localhost OAuth callback receiver:
/// - Fails closed if `expected_state` is empty
/// - Requires HTTP `GET`, leading `/`, and exact `expected_path` (when specified)
/// - Compares `state` in constant time and ignores forged cross-tab requests (HTTP 400 + continue)
/// - Emits strict security response headers (`Cache-Control: no-store`, `Referrer-Policy: no-referrer`, CSP)
pub async fn accept_oauth_code_for_path(
    listener: tokio::net::TcpListener,
    port: u16,
    expected_state: &str,
    expected_path: Option<&str>,
    mut cancel: Option<tokio::sync::oneshot::Receiver<()>>,
) -> Result<String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    if expected_state.trim().is_empty() {
        return Err(KanalCastError::Auth {
            platform: "oauth".into(),
            message: "Internal OAuth error: expected_state cannot be empty.".into(),
        });
    }

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(300);
    let mut invalid_attempts: u32 = 0;

    loop {
        let accept_res = tokio::select! {
            _ = async {
                if let Some(ref mut rx) = cancel {
                    let _ = rx.await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                return Err(KanalCastError::Auth {
                    platform: "oauth".into(),
                    message: "OAuth sign-in was cancelled.".into(),
                });
            }
            _ = tokio::time::sleep_until(deadline) => {
                return Err(KanalCastError::Auth {
                    platform: "oauth".into(),
                    message: "Timed out waiting 5 minutes for browser OAuth callback.".into(),
                });
            }
            res = listener.accept() => res?,
        };

        let (mut socket, _) = accept_res;
        let mut buf = [0u8; 8192];
        let read_res = tokio::select! {
            _ = async {
                if let Some(ref mut rx) = cancel {
                    let _ = rx.await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                return Err(KanalCastError::Auth {
                    platform: "oauth".into(),
                    message: "OAuth sign-in was cancelled.".into(),
                });
            }
            _ = tokio::time::sleep_until(deadline) => {
                return Err(KanalCastError::Auth {
                    platform: "oauth".into(),
                    message: "Timed out waiting 5 minutes for browser OAuth callback.".into(),
                });
            }
            r = tokio::time::timeout(std::time::Duration::from_secs(5), socket.read(&mut buf)) => r,
        };
        let n = match read_res {
            Ok(Ok(0)) | Err(_) => continue,
            Ok(Ok(n)) => n,
            Ok(Err(_)) => continue,
        };
        let req = String::from_utf8_lossy(&buf[..n]);
        let first_line = req.lines().next().unwrap_or("");
        let mut parts = first_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let path = parts.next().unwrap_or("/");
        if method != "GET" || !path.starts_with('/') {
            let _ = socket
                .write_all(b"HTTP/1.1 400 Bad Request\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            continue;
        }
        if path == "/favicon.ico" {
            let _ = socket
                .write_all(b"HTTP/1.1 404 Not Found\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            continue;
        }

        let full = format!("http://127.0.0.1:{port}{path}");
        let parsed = match url::Url::parse(&full) {
            Ok(u) if u.host_str() == Some("127.0.0.1") => u,
            _ => {
                let _ = socket
                    .write_all(b"HTTP/1.1 400 Bad Request\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
                continue;
            }
        };

        let path_matches = match expected_path {
            Some(ep) => parsed.path() == ep,
            None => parsed.path().starts_with("/callback/"),
        };
        if !path_matches {
            let _ = socket
                .write_all(b"HTTP/1.1 404 Not Found\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            continue;
        }

        let mut code = None;
        let mut state = None;
        let mut error = None;
        for (k, v) in parsed.query_pairs() {
            match k.as_ref() {
                "code" => code = Some(v.into_owned()),
                "state" => state = Some(v.into_owned()),
                "error" | "error_description" => error = Some(v.into_owned()),
                _ => {}
            }
        }

        if code.is_none() && error.is_none() {
            let _ = socket
                .write_all(b"HTTP/1.1 204 No Content\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")
                .await;
            continue;
        }

        let state_valid = state
            .as_deref()
            .map(|s| constant_time_eq(s, expected_state))
            .unwrap_or(false);

        // Ignore forged cross-origin/local requests with invalid state instead of aborting the active login.
        if !state_valid {
            invalid_attempts += 1;
            let body = "<html><body style='font-family:sans-serif;background:#0B0F1E;color:#FF4B3E;padding:48px'>\
                <h2>KanalCast - Invalid OAuth State</h2>\
                <p>Ignored request with missing or mismatched OAuth state. Complete sign-in in the tab opened by KanalCast.</p></body></html>";
            let resp = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            if invalid_attempts >= 20 {
                return Err(KanalCastError::Auth {
                    platform: "oauth".into(),
                    message: "Aborted OAuth listener after repeated invalid state attempts.".into(),
                });
            }
            continue;
        }

        let auth_ok = code.is_some() && error.is_none();
        let html = if auth_ok {
            "<html><body style='font-family:sans-serif;background:#0B0F1E;color:#F2EBDD;padding:48px'>\
            <h2>KanalCast - Authorization Code Received</h2>\
            <p>Returning to KanalCast to verify credentials and save your token. Check the KanalCast window for final status.</p></body></html>"
        } else {
            "<html><body style='font-family:sans-serif;background:#0B0F1E;color:#FF4B3E;padding:48px'>\
            <h2>KanalCast - Authorization Failed</h2>\
            <p>Check the terminal or desktop app for details.</p></body></html>"
        };
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
        );
        let _ = socket.write_all(resp.as_bytes()).await;

        if let Some(err) = error {
            return Err(KanalCastError::Auth {
                platform: "oauth".into(),
                message: format!(
                    "Provider returned OAuth error: {}",
                    crate::http::sanitize_error_text(&err, 200)
                ),
            });
        }
        return code.ok_or_else(|| KanalCastError::Auth {
            platform: "oauth".into(),
            message: "Callback did not include an authorization code.".into(),
        });
    }
}

/// Starts a one-shot local HTTP callback listener (`127.0.0.1:{port}`) to capture `?code=...`
/// from OAuth2 redirects during interactive CLI/Desktop sign-in.
pub async fn wait_for_oauth_code(port: u16, expected_state: &str) -> Result<String> {
    let listener = bind_oauth_listener(port).await?;
    accept_oauth_code(listener, port, expected_state, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_oauth_code_handles_urls_queries_and_fragments() {
        assert_eq!(
            extract_oauth_code("https://example.com/callback?code=AQB_test_123&state=xyz#_"),
            "AQB_test_123"
        );
        assert_eq!(
            extract_oauth_code("?code=tok_999&scopes=basic"),
            "tok_999"
        );
        assert_eq!(extract_oauth_code("raw_code_abc#_"), "raw_code_abc");
        assert_eq!(extract_oauth_code("  clean_code  "), "clean_code");
        assert_eq!(
            extract_oauth_state("https://example.com/callback?code=AQB_test_123&state=xyz#_")
                .as_deref(),
            Some("xyz")
        );
        assert_eq!(extract_oauth_state("raw_code_only"), None);
    }

    #[test]
    fn generate_pkce_hex_produces_lowercase_sha256_hex() {
        let (verifier, challenge, state) = generate_pkce_hex();
        assert!(!verifier.is_empty());
        assert!(!state.is_empty());
        assert_eq!(challenge.len(), 64);
        assert!(challenge.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    #[test]
    fn constant_time_eq_verifies_exact_state_match() {
        assert!(constant_time_eq("state_abc_123", "state_abc_123"));
        assert!(!constant_time_eq("state_abc_123", "state_abc_124"));
        assert!(!constant_time_eq("short", "longer_value"));
        assert!(!constant_time_eq("", "nonempty"));
    }

    #[test]
    fn parse_platform_timestamp_handles_rfc3339_and_meta_plus0000() {
        let z = parse_platform_timestamp("2026-05-01T12:30:00Z").expect("rfc3339 Z");
        assert_eq!(z.to_rfc3339(), "2026-05-01T12:30:00+00:00");

        let meta = parse_platform_timestamp("2026-05-01T12:30:00+0000").expect("meta +0000");
        assert_eq!(meta.to_rfc3339(), "2026-05-01T12:30:00+00:00");

        assert!(parse_platform_timestamp("not-a-timestamp").is_none());
    }
}
