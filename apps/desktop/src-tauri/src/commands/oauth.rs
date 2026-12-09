use crate::security::map_err;
use crate::state::{
    ManualOAuthPending, ManualOAuthState, MetaDiscoveryResponse, OAuthCancelState,
    OAuthCompleteResult, OAuthManualStart,
};
use chrono::{Duration, Utc};
use kanalcast_core::config::{AppConfig, SecretKey, SecretStore};
use kanalcast_core::http::validate_https_redirect_uri;
use kanalcast_core::platforms::meta::MetaClient;
use kanalcast_core::platforms::threads::ThreadsClient;
use kanalcast_core::platforms::tiktok::TiktokClient;
use kanalcast_core::platforms::youtube::YoutubeClient;
use kanalcast_core::platforms::{
    accept_oauth_code_for_path, bind_oauth_listener, constant_time_eq, extract_oauth_code,
    extract_oauth_state, generate_pkce, generate_pkce_hex,
};
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
pub fn oauth_cancel_localhost_cmd(
    cancel_state: tauri::State<'_, OAuthCancelState>,
) -> Result<(), String> {
    if let Ok(mut guard) = cancel_state.0.lock() {
        if let Some(tx) = guard.take() {
            let _ = tx.send(());
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn oauth_login_localhost_cmd(
    app: tauri::AppHandle,
    cancel_state: tauri::State<'_, OAuthCancelState>,
    provider: String,
) -> Result<OAuthCompleteResult, String> {
    let prov = provider.trim().to_ascii_lowercase();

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

    // Prepare client + OAuth URL off the async worker BEFORE binding listener so missing secrets fail immediately.
    let prov_bg = prov.clone();
    let (auth_url, redirect_uri, state, pkce_ver) = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let res = match prov_bg.as_str() {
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
        Ok::<(String, String, String, Option<String>), String>(res)
    })
    .await
    .map_err(map_err)??;

    let mut listener_opt = None;
    let mut last_bind_err = String::new();
    for _ in 0..6 {
        match bind_oauth_listener(8765).await {
            Ok(l) => {
                listener_opt = Some(l);
                break;
            }
            Err(e) => {
                last_bind_err = map_err(e);
                tokio::time::sleep(std::time::Duration::from_millis(75)).await;
            }
        }
    }
    let listener = listener_opt.ok_or_else(|| map_err(last_bind_err))?;

    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut guard = cancel_state
            .0
            .lock()
            .map_err(|_| "OAuth state lock poisoned".to_string())?;
        *guard = Some(tx);
    }

    if let Err(e) = app.opener().open_url(&auth_url, None::<&str>) {
        if let Ok(mut guard) = cancel_state.0.lock() {
            *guard = None;
        }
        return Err(map_err(format!("Failed to open browser for OAuth: {e}")));
    }

    let expected_cb_path = url::Url::parse(&redirect_uri)
        .ok()
        .map(|u| u.path().to_string());
    let auth_code_res =
        accept_oauth_code_for_path(listener, 8765, &state, expected_cb_path.as_deref(), Some(rx))
            .await
            .map_err(map_err);
    if let Ok(mut guard) = cancel_state.0.lock() {
        *guard = None;
    }
    let auth_code = auth_code_res?;

    let (message, reloaded, credentials) = match prov.as_str() {
        "youtube" | "yt" => {
            let yt = tokio::task::spawn_blocking(|| {
                let cfg = AppConfig::load().map_err(map_err)?;
                YoutubeClient::from_config(&cfg).map_err(map_err)
            })
            .await
            .map_err(map_err)??;
            let meta = yt
                .exchange_code_with_meta(&auth_code, &redirect_uri, pkce_ver.as_deref().unwrap_or(""))
                .await
                .map_err(map_err)?;
            let (token_mode, expires_at, msg) = if let Some(sec) = meta.refresh_expires_in {
                (
                    "testing".to_string(),
                    Some((Utc::now() + Duration::seconds(sec as i64)).to_rfc3339()),
                    "YouTube connected (Testing mode: 7-day token detected and saved).".to_string(),
                )
            } else {
                (
                    "production".to_string(),
                    None,
                    "YouTube connected (Production mode: long-lived token saved securely).".to_string(),
                )
            };
            let refresh_token = meta.refresh_token;
            let (reloaded, credentials) = tokio::task::spawn_blocking(move || {
                SecretStore::set(SecretKey::YoutubeRefreshToken, &refresh_token).map_err(map_err)?;
                let reloaded = AppConfig::update(|c| {
                    c.youtube_token_mode = token_mode;
                    c.youtube_token_expires_at = expires_at;
                })
                .map_err(map_err)?;
                let credentials = SecretStore::status_report(&reloaded);
                Ok::<(AppConfig, Vec<kanalcast_core::models::PlatformCredentialStatus>), String>((
                    reloaded,
                    credentials,
                ))
            })
            .await
            .map_err(map_err)??;
            (msg, reloaded, credentials)
        }
        _ => {
            let meta = tokio::task::spawn_blocking(|| {
                let cfg = AppConfig::load().map_err(map_err)?;
                MetaClient::from_config(&cfg).map_err(map_err)
            })
            .await
            .map_err(map_err)??;
            let (long_token, expires_in) = meta
                .exchange_code_for_long_lived_with_meta(&auth_code, &redirect_uri)
                .await
                .map_err(map_err)?;
            let expires_at =
                expires_in.map(|s| (Utc::now() + Duration::seconds(s as i64)).to_rfc3339());
            let disc = meta.discover_page_and_ig_ids_detailed(&long_token).await;
            let found_id = disc.page_id.is_some() || disc.ig_user_id.is_some();
            let disc_page_id = disc.page_id;
            let disc_ig_id = disc.ig_user_id;
            let auto_note = if found_id && disc.diagnostic.is_none() {
                " Page & IG IDs auto-detected.".to_string()
            } else if let Some(diag) = disc.diagnostic {
                format!(" {diag}")
            } else {
                String::new()
            };
            let (reloaded, credentials) = tokio::task::spawn_blocking(move || {
                SecretStore::set(SecretKey::MetaAccessToken, &long_token).map_err(map_err)?;
                let reloaded = AppConfig::update(|c| {
                    c.meta_token_expires_at = expires_at;
                    if let Some(id) = disc_page_id {
                        c.meta_page_id = id;
                    }
                    if let Some(id) = disc_ig_id {
                        c.meta_ig_user_id = id;
                    }
                })
                .map_err(map_err)?;
                let credentials = SecretStore::status_report(&reloaded);
                Ok::<(AppConfig, Vec<kanalcast_core::models::PlatformCredentialStatus>), String>((
                    reloaded,
                    credentials,
                ))
            })
            .await
            .map_err(map_err)??;
            (
                format!("Meta connected (60-day token saved securely).{auto_note}"),
                reloaded,
                credentials,
            )
        }
    };

    Ok(OAuthCompleteResult {
        provider: prov,
        message,
        config: reloaded,
        credentials,
    })
}

#[tauri::command]
pub fn oauth_cancel_manual_cmd(
    manual_state: tauri::State<'_, ManualOAuthState>,
) -> Result<(), String> {
    if let Ok(mut guard) = manual_state.0.lock() {
        *guard = None;
    }
    Ok(())
}

#[tauri::command]
pub async fn oauth_start_manual_cmd(
    app: tauri::AppHandle,
    manual_state: tauri::State<'_, ManualOAuthState>,
    provider: String,
    redirect_uri: String,
) -> Result<OAuthManualStart, String> {
    let prov = provider.trim().to_ascii_lowercase();
    let redir = redirect_uri.trim().to_string();
    validate_https_redirect_uri(&redir).map_err(map_err)?;

    let redir_bg = redir.clone();
    let (canonical_prov, auth_url, state, verifier) = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let res = match prov.as_str() {
            "meta" | "instagram" | "facebook" => {
                let meta = MetaClient::from_config(&cfg).map_err(map_err)?;
                let (_ver, _ch, st) = generate_pkce();
                ("meta".to_string(), meta.build_auth_url(&redir_bg, &st), st, None)
            }
            "threads" | "th" => {
                let th = ThreadsClient::from_config(&cfg).map_err(map_err)?;
                let (_ver, _ch, st) = generate_pkce();
                ("threads".to_string(), th.build_auth_url(&redir_bg, &st), st, None)
            }
            "tiktok" | "tt" => {
                let tt = TiktokClient::from_env_or_store().map_err(map_err)?;
                // TikTok OAuth v2 requires lowercase hexadecimal SHA-256 PKCE code_challenge.
                let (ver, ch, st) = generate_pkce_hex();
                (
                    "tiktok".to_string(),
                    tt.build_auth_url(&redir_bg, &st, &ch),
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

        if cfg.oauth_https_redirect_uri != redir_bg {
            let redir_save = redir_bg.clone();
            AppConfig::update(|c| {
                c.oauth_https_redirect_uri = redir_save;
            })
            .map_err(map_err)?;
        }
        Ok(res)
    })
    .await
    .map_err(map_err)??;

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
        .map_err(|e| map_err(format!("Failed to open browser for OAuth: {e}")))?;

    // Keep PKCE verifier server-side only; never expose it back to the webview.
    Ok(OAuthManualStart {
        provider: canonical_prov,
        auth_url,
        state,
        verifier: None,
    })
}

#[tauri::command]
pub async fn oauth_complete_manual_cmd(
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

    let got_state = extract_oauth_state(&code_or_url).ok_or_else(|| {
        "Missing OAuth 'state' parameter. Click 'Copy Full URL' on the callback page (including ?code=...&state=...) and paste the full URL here."
            .to_string()
    })?;

    let pend = {
        let mut guard = manual_state
            .0
            .lock()
            .map_err(|_| "Manual OAuth state lock poisoned".to_string())?;
        let Some(current) = guard.as_ref().filter(|p| p.provider == prov) else {
            return Err(
                "No active OAuth Step 1 session found for this provider. Click Step 1 first."
                    .to_string(),
            );
        };
        if Utc::now() > current.expires_at {
            *guard = None;
            return Err(
                "OAuth Step 1 session expired (>10 minutes). Click Step 1 again.".to_string(),
            );
        }
        if current.state.is_empty() || !constant_time_eq(&got_state, &current.state) {
            return Err(
                "OAuth state mismatch (possible CSRF or stale login link). Start Step 1 again."
                    .to_string(),
            );
        }
        // Atomically consume pending OAuth state on CSRF match so concurrent replays fail closed.
        guard
            .take()
            .ok_or_else(|| "OAuth Step 1 session already consumed.".to_string())?
    };

    let redir = pend.redirect_uri.clone();
    let _ = redirect_uri;
    let effective_verifier = pend.verifier.clone().or(verifier);

    let (message, reloaded, credentials) = match prov.as_str() {
        "meta" => {
            let meta = tokio::task::spawn_blocking(|| {
                let cfg = AppConfig::load().map_err(map_err)?;
                MetaClient::from_config(&cfg).map_err(map_err)
            })
            .await
            .map_err(map_err)??;
            let (long_token, expires_in) = meta
                .exchange_code_for_long_lived_with_meta(&code, &redir)
                .await
                .map_err(map_err)?;
            let expires_at =
                expires_in.map(|s| (Utc::now() + Duration::seconds(s as i64)).to_rfc3339());
            let disc = meta.discover_page_and_ig_ids_detailed(&long_token).await;
            let found_id = disc.page_id.is_some() || disc.ig_user_id.is_some();
            let disc_page_id = disc.page_id;
            let disc_ig_id = disc.ig_user_id;
            let auto_note = if found_id && disc.diagnostic.is_none() {
                " Page & IG IDs auto-detected.".to_string()
            } else if let Some(diag) = disc.diagnostic {
                format!(" {diag}")
            } else {
                String::new()
            };
            let (reloaded, credentials) = tokio::task::spawn_blocking(move || {
                SecretStore::set(SecretKey::MetaAccessToken, &long_token).map_err(map_err)?;
                let reloaded = AppConfig::update(|c| {
                    c.meta_token_expires_at = expires_at;
                    if let Some(id) = disc_page_id {
                        c.meta_page_id = id;
                    }
                    if let Some(id) = disc_ig_id {
                        c.meta_ig_user_id = id;
                    }
                })
                .map_err(map_err)?;
                let credentials = SecretStore::status_report(&reloaded);
                Ok::<(AppConfig, Vec<kanalcast_core::models::PlatformCredentialStatus>), String>((
                    reloaded,
                    credentials,
                ))
            })
            .await
            .map_err(map_err)??;
            (
                format!("Meta connected (60-day token saved securely).{auto_note}"),
                reloaded,
                credentials,
            )
        }
        "threads" => {
            let th = tokio::task::spawn_blocking(|| {
                let cfg = AppConfig::load().map_err(map_err)?;
                ThreadsClient::from_config(&cfg).map_err(map_err)
            })
            .await
            .map_err(map_err)??;
            let (long_token, user_id, expires_in) = th
                .exchange_code_for_long_lived_with_meta(&code, &redir)
                .await
                .map_err(map_err)?;
            let expires_at =
                expires_in.map(|s| (Utc::now() + Duration::seconds(s as i64)).to_rfc3339());
            let clean_uid = user_id.trim().to_string();
            let has_uid = !clean_uid.is_empty();
            let (reloaded, credentials) = tokio::task::spawn_blocking(move || {
                SecretStore::set(SecretKey::ThreadsAccessToken, &long_token).map_err(map_err)?;
                let reloaded = AppConfig::update(|c| {
                    if !clean_uid.is_empty() {
                        c.threads_user_id = clean_uid;
                    }
                    c.threads_token_expires_at = expires_at;
                })
                .map_err(map_err)?;
                let credentials = SecretStore::status_report(&reloaded);
                Ok::<(AppConfig, Vec<kanalcast_core::models::PlatformCredentialStatus>), String>((
                    reloaded,
                    credentials,
                ))
            })
            .await
            .map_err(map_err)??;
            let msg = if has_uid || !reloaded.threads_user_id.trim().is_empty() {
                "Threads connected. 60-day token and User ID saved securely.".to_string()
            } else {
                "Threads 60-day token saved, but Threads User ID could not be auto-detected. Click Detect Threads ID to retry.".to_string()
            };
            (msg, reloaded, credentials)
        }
        _ => {
            let tt = tokio::task::spawn_blocking(|| TiktokClient::from_env_or_store().map_err(map_err))
                .await
                .map_err(map_err)??;
            let ver = effective_verifier
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| "Missing PKCE verifier. Start Step 1 again first.".to_string())?;
            let meta = tt
                .exchange_code_with_meta(&code, &redir, &ver)
                .await
                .map_err(map_err)?;
            if meta.refresh_token.trim().is_empty() {
                return Err(
                    "TikTok did not return a refresh_token. Revoke app authorization in TikTok settings and retry."
                        .to_string(),
                );
            }
            let open_id = meta.open_id;
            let expires_at = meta
                .refresh_expires_in
                .map(|s| (Utc::now() + Duration::seconds(s as i64)).to_rfc3339());
            let refresh_token = meta.refresh_token;
            let (reloaded, credentials) = tokio::task::spawn_blocking(move || {
                SecretStore::set(SecretKey::TiktokRefreshToken, &refresh_token).map_err(map_err)?;
                let reloaded = AppConfig::update(|c| {
                    if !open_id.is_empty() {
                        c.tiktok_open_id = open_id;
                    }
                    c.tiktok_token_expires_at = expires_at;
                })
                .map_err(map_err)?;
                let credentials = SecretStore::status_report(&reloaded);
                Ok::<(AppConfig, Vec<kanalcast_core::models::PlatformCredentialStatus>), String>((
                    reloaded,
                    credentials,
                ))
            })
            .await
            .map_err(map_err)??;
            (
                "TikTok connected. Refresh token and Open ID saved securely.".to_string(),
                reloaded,
                credentials,
            )
        }
    };

    Ok(OAuthCompleteResult {
        provider: prov,
        message,
        config: reloaded,
        credentials,
    })
}

#[tauri::command]
pub async fn discover_meta_ids_cmd() -> Result<MetaDiscoveryResponse, String> {
    let token = tokio::task::spawn_blocking(|| {
        SecretStore::get(SecretKey::MetaAccessToken)
            .ok_or_else(|| "Meta access token not found. Sign in to Meta first.".to_string())
    })
    .await
    .map_err(map_err)??;
    let disc = MetaClient::discover_page_and_ig_ids_with_token(&token).await;

    let disc_pid = disc.page_id.clone();
    let disc_iid = disc.ig_user_id.clone();
    let (reloaded, credentials) = tokio::task::spawn_blocking(move || {
        let reloaded = if disc_pid.is_some() || disc_iid.is_some() {
            AppConfig::update(|c| {
                if let Some(pid) = disc_pid {
                    c.meta_page_id = pid;
                }
                if let Some(iid) = disc_iid {
                    c.meta_ig_user_id = iid;
                }
            })
            .map_err(map_err)?
        } else {
            AppConfig::load().map_err(map_err)?
        };
        let credentials = SecretStore::status_report(&reloaded);
        Ok::<(AppConfig, Vec<kanalcast_core::models::PlatformCredentialStatus>), String>((
            reloaded,
            credentials,
        ))
    })
    .await
    .map_err(map_err)??;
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
pub async fn discover_threads_id_cmd() -> Result<OAuthCompleteResult, String> {
    let token = tokio::task::spawn_blocking(|| {
        SecretStore::get(SecretKey::ThreadsAccessToken)
            .ok_or_else(|| "Threads access token not found. Sign in to Threads first.".to_string())
    })
    .await
    .map_err(map_err)??;
    let (user_id, username) = ThreadsClient::discover_user_id_with_token(&token)
        .await
        .map_err(map_err)?;
    let uid_for_msg = user_id.clone();
    let (reloaded, credentials) = tokio::task::spawn_blocking(move || {
        let reloaded = AppConfig::update(|c| {
            c.threads_user_id = user_id;
        })
        .map_err(map_err)?;
        let credentials = SecretStore::status_report(&reloaded);
        Ok::<(AppConfig, Vec<kanalcast_core::models::PlatformCredentialStatus>), String>((
            reloaded,
            credentials,
        ))
    })
    .await
    .map_err(map_err)??;
    let handle_suffix = username
        .map(|u| format!(" (@{u})"))
        .unwrap_or_default();
    Ok(OAuthCompleteResult {
        provider: "threads".into(),
        message: format!("Threads User ID detected and saved: {uid_for_msg}{handle_suffix}."),
        config: reloaded,
        credentials,
    })
}

#[tauri::command]
pub async fn oauth_refresh_threads_cmd() -> Result<OAuthCompleteResult, String> {
    let needs_uid = tokio::task::spawn_blocking(|| {
        AppConfig::load()
            .map(|cfg| cfg.threads_user_id.trim().is_empty())
            .unwrap_or(true)
    })
    .await
    .map_err(map_err)?;
    let (refreshed, expires_in) = ThreadsClient::refresh_long_lived_token_with_stored_token()
        .await
        .map_err(map_err)?;
    let discovered_uid = if needs_uid {
        ThreadsClient::discover_user_id_with_token(&refreshed)
            .await
            .ok()
            .map(|(id, _)| id)
    } else {
        None
    };
    let uid_detected = discovered_uid.is_some();
    let expires_at = expires_in.map(|s| (Utc::now() + Duration::seconds(s as i64)).to_rfc3339());
    let (reloaded, credentials) = tokio::task::spawn_blocking(move || {
        SecretStore::set(SecretKey::ThreadsAccessToken, &refreshed).map_err(map_err)?;
        let reloaded = AppConfig::update(|c| {
            c.threads_token_expires_at = expires_at;
            if c.threads_user_id.trim().is_empty() {
                if let Some(uid) = discovered_uid {
                    c.threads_user_id = uid;
                }
            }
        })
        .map_err(map_err)?;
        let credentials = SecretStore::status_report(&reloaded);
        Ok::<(AppConfig, Vec<kanalcast_core::models::PlatformCredentialStatus>), String>((
            reloaded,
            credentials,
        ))
    })
    .await
    .map_err(map_err)??;
    let message = if uid_detected {
        "Threads token extended for another 60 days and Threads User ID auto-detected.".into()
    } else {
        "Threads token extended for another 60 days.".into()
    };
    Ok(OAuthCompleteResult {
        provider: "threads".into(),
        message,
        config: reloaded,
        credentials,
    })
}
