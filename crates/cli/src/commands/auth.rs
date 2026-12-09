use crate::io_safety::read_secret_from_stdin;
use anyhow::Result;
use chrono::Utc;
use kanalcast_core::config::{AppConfig, SecretKey, SecretStore, Zeroizing};
use kanalcast_core::http::{sanitize_error_text, validate_https_redirect_uri};
use kanalcast_core::platforms::meta::MetaClient;
use kanalcast_core::platforms::threads::ThreadsClient;
use kanalcast_core::platforms::tiktok::TiktokClient;
use kanalcast_core::platforms::youtube::YoutubeClient;
use kanalcast_core::platforms::{
    accept_oauth_code_for_path, bind_oauth_listener, clear_cli_oauth_state, constant_time_eq,
    extract_oauth_code, extract_oauth_state, generate_pkce, generate_pkce_hex,
    peek_cli_oauth_state, save_cli_oauth_state,
};
use std::process::ExitCode;

/// Resolves and validates the HTTPS redirect URI consistently across Meta, Threads, and TikTok,
/// falling back to `cfg.oauth_https_redirect_uri` when `--redirect-uri` is omitted.
pub fn resolve_https_redirect_uri(
    redirect_uri: Option<String>,
    cfg: &AppConfig,
    provider_label: &str,
) -> Result<String> {
    let redir = redirect_uri
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let saved = cfg.oauth_https_redirect_uri.trim();
            if saved.starts_with("https://") {
                Some(saved.to_string())
            } else {
                None
            }
        })
        .ok_or_else(|| {
            anyhow::anyhow!(
                "{provider_label} requires --redirect-uri https://<your-registered-domain>/callback.html (or configure oauth_https_redirect_uri in Settings)"
            )
        })?;
    validate_https_redirect_uri(&redir)?;
    Ok(redir)
}

/// Validates a YouTube local OAuth redirect URI and extracts its TCP port.
pub fn parse_youtube_local_redirect(redirect_uri: Option<String>) -> Result<(String, u16)> {
    let redir = redirect_uri
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:8765/callback/youtube".to_string());
    let parsed_redir = url::Url::parse(&redir)
        .map_err(|e| anyhow::anyhow!("Invalid YouTube --redirect-uri '{redir}': {e}"))?;
    let host = parsed_redir.host_str().unwrap_or("");
    if parsed_redir.scheme() != "http"
        || (host != "127.0.0.1" && host != "localhost")
        || parsed_redir.path() != "/callback/youtube"
    {
        anyhow::bail!(
            "YouTube local OAuth --redirect-uri must be http://127.0.0.1:<port>/callback/youtube or http://localhost:<port>/callback/youtube."
        );
    }
    let port = parsed_redir.port().unwrap_or(8765);
    Ok((redir, port))
}

async fn resolve_manual_code_input(
    code: Option<String>,
    code_stdin: bool,
) -> Result<Option<Zeroizing<String>>> {
    if code_stdin {
        let val =
            tokio::task::spawn_blocking(|| read_secret_from_stdin("OAuth callback URL/code"))
                .await??;
        if val.is_empty() {
            anyhow::bail!("OAuth callback URL/code read from stdin was empty.");
        }
        return Ok(Some(val));
    }
    Ok(code.map(|s| Zeroizing::new(s.trim().to_string())))
}

/// Verifies CSRF state and redirect URI against the saved Step 1 pending CLI OAuth record,
/// then clears the pending record and returns `(clean_code, saved_pkce_verifier)`.
fn verify_https_oauth_step2(
    provider: &str,
    provider_label: &str,
    redir: &str,
    raw_code_or_url: &str,
) -> Result<(String, Option<String>)> {
    let pend = peek_cli_oauth_state(provider).ok_or_else(|| {
        anyhow::anyhow!(
            "No active/unexpired {provider_label} Step 1 OAuth session found. Run Step 1 first."
        )
    })?;
    if pend.redirect_uri != redir {
        anyhow::bail!("Redirect URI mismatch with Step 1 session. Run Step 1 again.");
    }
    let got_state = extract_oauth_state(raw_code_or_url).ok_or_else(|| {
        anyhow::anyhow!(
            "Missing OAuth state parameter. Paste the full redirect URL (including ?code=...&state=...) from Step 1."
        )
    })?;
    if !constant_time_eq(&got_state, &pend.state) {
        anyhow::bail!(
            "OAuth state mismatch (possible CSRF or stale login link). Run Step 1 again."
        );
    }
    let clean_code = extract_oauth_code(raw_code_or_url);
    if clean_code.is_empty() {
        anyhow::bail!(
            "Authorization code is empty. Paste the full redirect URL (including ?code=...&state=...)."
        );
    }
    clear_cli_oauth_state();
    Ok((clean_code, pend.verifier))
}

pub async fn cmd_auth(
    cfg: &AppConfig,
    platform: String,
    redirect_uri: Option<String>,
    code: Option<String>,
    code_stdin: bool,
) -> Result<ExitCode> {
    match platform.to_ascii_lowercase().as_str() {
        "youtube" | "yt" => {
            let yt = YoutubeClient::from_config_async(cfg).await?;
            let (redir, port) = parse_youtube_local_redirect(redirect_uri)?;
            let (pkce_ver, challenge, state) = generate_pkce();

            // Bind the local callback listener BEFORE printing the auth URL so there is
            // no race between user approval and listener readiness.
            let listener = bind_oauth_listener(port).await?;
            let auth_url = yt.build_auth_url(&redir, &state, &challenge);
            println!("Open this URL in your browser to authorize YouTube:\n\n{auth_url}\n");
            println!("Waiting for OAuth callback on {redir} ...");

            let auth_code =
                accept_oauth_code_for_path(listener, port, &state, Some("/callback/youtube"), None)
                    .await?;
            let meta = yt
                .exchange_code_with_meta(&auth_code, &redir, &pkce_ver)
                .await?;
            SecretStore::set_async(SecretKey::YoutubeRefreshToken, meta.refresh_token).await?;

            let (mode, expires_at, msg) = if let Some(sec) = meta.refresh_expires_in {
                (
                    "testing".to_string(),
                    Some((Utc::now() + chrono::Duration::seconds(sec as i64)).to_rfc3339()),
                    "YouTube authorized (Testing mode, 7-day refresh token stored securely).",
                )
            } else {
                (
                    "production".to_string(),
                    None,
                    "YouTube authorized (Production mode, long-lived refresh token stored securely).",
                )
            };
            tokio::task::spawn_blocking(move || {
                AppConfig::update(|c| {
                    c.youtube_token_mode = mode;
                    c.youtube_token_expires_at = expires_at;
                })
            })
            .await??;
            println!("{msg}");
        }

        "meta" | "instagram" | "facebook" => {
            let meta = MetaClient::from_config_async(cfg).await?;
            let redir = resolve_https_redirect_uri(redirect_uri, cfg, "Meta")?;
            let manual_code = resolve_manual_code_input(code, code_stdin).await?;
            let Some(raw_code) = manual_code else {
                let (_ver, _ch, state) = generate_pkce();
                let redir_bg = redir.clone();
                let state_bg = state.clone();
                tokio::task::spawn_blocking(move || {
                    save_cli_oauth_state("meta", &redir_bg, &state_bg, None)
                })
                .await??;
                let auth_url = meta.build_auth_url(&redir, &state);
                println!(
                    "Step 1 - Open this URL in your browser to authorize Meta (Instagram + Facebook):\n\n{auth_url}\n"
                );
                println!(
                    "Step 2 - After redirect to {redir}, copy the FULL URL (including ?code=...&state=...) and pipe it securely:\n  echo \"<PASTE_FULL_URL>\" | kanalcast auth meta --redirect-uri \"{redir}\" --code-stdin"
                );
                return Ok(ExitCode::SUCCESS);
            };

            let redir_bg = redir.clone();
            let (auth_code, _) = tokio::task::spawn_blocking(move || {
                verify_https_oauth_step2("meta", "Meta", &redir_bg, &raw_code)
            })
            .await??;

            let (long_token, expires_in) = meta
                .exchange_code_for_long_lived_with_meta(&auth_code, &redir)
                .await?;
            let expires_at =
                expires_in.map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());

            let disc = meta.discover_page_and_ig_ids_detailed(&long_token).await;
            let disc_page_id = disc.page_id;
            let disc_ig_id = disc.ig_user_id;
            if let Some(diag) = disc.diagnostic {
                eprintln!("Note: {}", sanitize_error_text(&diag, 500));
            }

            SecretStore::set_async(SecretKey::MetaAccessToken, long_token).await?;
            tokio::task::spawn_blocking(move || {
                AppConfig::update(|c| {
                    c.meta_token_expires_at = expires_at;
                    if let Some(id) = disc_page_id {
                        c.meta_page_id = id;
                    }
                    if let Some(id) = disc_ig_id {
                        c.meta_ig_user_id = id;
                    }
                })
            })
            .await??;
            println!("Meta authorized! 60-day long-lived token stored securely.");
        }

        "threads" | "th" => {
            let th = ThreadsClient::from_config_async(cfg).await?;
            let redir = resolve_https_redirect_uri(redirect_uri, cfg, "Threads")?;
            let manual_code = resolve_manual_code_input(code, code_stdin).await?;
            if let Some(raw_code) = manual_code {
                let redir_bg = redir.clone();
                let (clean_code, _) = tokio::task::spawn_blocking(move || {
                    verify_https_oauth_step2("threads", "Threads", &redir_bg, &raw_code)
                })
                .await??;
                let (long_token, user_id, expires_in) = th
                    .exchange_code_for_long_lived_with_meta(&clean_code, &redir)
                    .await?;
                let expires_at = expires_in
                    .map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
                SecretStore::set_async(SecretKey::ThreadsAccessToken, long_token).await?;
                tokio::task::spawn_blocking(move || {
                    AppConfig::update(|c| {
                        if !user_id.is_empty() {
                            c.threads_user_id = user_id;
                        }
                        c.threads_token_expires_at = expires_at;
                    })
                })
                .await??;
                println!("Threads authorized! 60-day long-lived token stored securely.");
            } else {
                let (_ver, _ch, state) = generate_pkce();
                let redir_bg = redir.clone();
                let state_bg = state.clone();
                tokio::task::spawn_blocking(move || {
                    save_cli_oauth_state("threads", &redir_bg, &state_bg, None)
                })
                .await??;
                let auth_url = th.build_auth_url(&redir, &state);
                println!("1) Open this URL in your browser:\n\n{auth_url}\n");
                println!(
                    "2) After redirect, copy the FULL redirect URL (including ?code=...&state=...) and run:\n   \
                    echo \"<FULL_URL>\" | kanalcast auth threads --redirect-uri \"{redir}\" --code-stdin"
                );
            }
        }

        "refresh" | "refresh-threads" => {
            let (refreshed, expires_in) =
                ThreadsClient::refresh_long_lived_token_with_stored_token().await?;
            let discovered_uid = if cfg.threads_user_id.trim().is_empty() {
                ThreadsClient::discover_user_id_with_token(&refreshed)
                    .await
                    .ok()
                    .map(|(id, _)| id)
            } else {
                None
            };
            let expires_at =
                expires_in.map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
            SecretStore::set_async(SecretKey::ThreadsAccessToken, refreshed).await?;
            tokio::task::spawn_blocking(move || {
                AppConfig::update(|c| {
                    c.threads_token_expires_at = expires_at;
                    if c.threads_user_id.trim().is_empty() {
                        if let Some(uid) = discovered_uid {
                            c.threads_user_id = uid;
                        }
                    }
                })
            })
            .await??;
            println!("Threads token refreshed for another 60 days.");
        }

        "tiktok" | "tt" => {
            let tt = TiktokClient::from_env_or_store_async().await?;
            let redir = resolve_https_redirect_uri(redirect_uri, cfg, "TikTok")?;
            let manual_code = resolve_manual_code_input(code, code_stdin).await?;
            if let Some(raw_code) = manual_code {
                let redir_bg = redir.clone();
                let (clean_code, saved_verifier) = tokio::task::spawn_blocking(move || {
                    verify_https_oauth_step2("tiktok", "TikTok", &redir_bg, &raw_code)
                })
                .await??;
                let effective_verifier = saved_verifier.ok_or_else(|| {
                    anyhow::anyhow!(
                        "Missing saved PKCE verifier (expired or Step 1 not run). Run Step 1 again first."
                    )
                })?;
                let meta = tt
                    .exchange_code_with_meta(&clean_code, &redir, &effective_verifier)
                    .await?;
                if meta.refresh_token.trim().is_empty() {
                    anyhow::bail!(
                        "TikTok did not return a refresh_token. Revoke prior app authorization and retry."
                    );
                }
                let open_id = meta.open_id;
                let expires_at = meta
                    .refresh_expires_in
                    .map(|s| (Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339());
                SecretStore::set_async(SecretKey::TiktokRefreshToken, meta.refresh_token).await?;
                tokio::task::spawn_blocking(move || {
                    AppConfig::update(|c| {
                        if !open_id.is_empty() {
                            c.tiktok_open_id = open_id;
                        }
                        c.tiktok_token_expires_at = expires_at;
                    })
                })
                .await??;
                println!("TikTok authorized! Refresh token stored securely.");
            } else {
                let (pkce_ver, challenge, state) = generate_pkce_hex();
                let redir_bg = redir.clone();
                let state_bg = state.clone();
                tokio::task::spawn_blocking(move || {
                    save_cli_oauth_state("tiktok", &redir_bg, &state_bg, Some(pkce_ver))
                })
                .await??;
                let auth_url = tt.build_auth_url(&redir, &state, &challenge);
                println!("1) Open this URL in your browser:\n\n{auth_url}\n");
                println!(
                    "2) After redirect, copy the FULL redirect URL (including ?code=...&state=...) and run:\n   \
                    echo \"<FULL_URL>\" | kanalcast auth tiktok --redirect-uri \"{redir}\" --code-stdin"
                );
            }
        }

        other => anyhow::bail!(
            "Unsupported auth provider '{other}'. Use youtube, meta, threads, refresh-threads, or tiktok."
        ),
    }

    Ok(ExitCode::SUCCESS)
}
