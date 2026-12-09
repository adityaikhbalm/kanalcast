use crate::config::{AppConfig, SecretKey, SecretStore};
use crate::error::{KanalCastError, Result};
use crate::http::{
    api_client, error_snippet, extract_safe_json_error, format_reqwest_error,
    format_retry_after_suffix, read_response_json_capped, validate_https_url_hosts,
    validate_numeric_id, validate_public_https_url,
};
use crate::models::{Platform, PublishOutcome, ThreadsOptions, VideoMetricSnapshot};
use chrono::Utc;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

pub const THREADS_API_BASE: &str = "https://graph.threads.net/v1.0";
const THREADS_SCOPES: &str = "threads_basic,threads_content_publish,threads_manage_insights";
const MAX_THREADS_JSON_BYTES: usize = 4 * 1024 * 1024; // 4 MiB

pub struct ThreadsClient {
    http: reqwest::Client,
    app_id: String,
    app_secret: String,
    user_id: String,
}

fn long_lived_exchange_params<'a>(
    app_secret: &'a str,
    short_token: &'a str,
) -> [(&'static str, &'a str); 3] {
    [
        ("grant_type", "th_exchange_token"),
        ("client_secret", app_secret),
        ("access_token", short_token.trim()),
    ]
}

fn refresh_token_params(long_token: &str) -> [(&'static str, &str); 2] {
    [
        ("grant_type", "th_refresh_token"),
        ("access_token", long_token.trim()),
    ]
}

fn format_long_lived_exchange_error(
    status: reqwest::StatusCode,
    raw_body: &str,
    parsed: &serde_json::Value,
) -> String {
    let code = parsed["error"]["code"].as_i64();
    let subcode = parsed["error"]["error_subcode"].as_i64();
    let hint = if code == Some(452) || subcode == Some(4279019) {
        " (Hint: in Development Mode, accept the Threads Tester invite inside Threads Settings -> Account -> Website permissions -> Invites, and verify THREADS_APP_ID / THREADS_APP_SECRET come from Threads API settings rather than main Facebook App settings.)"
    } else {
        ""
    };
    format!(
        "Threads long-lived token exchange failed ({status}): {}{hint}",
        error_snippet(raw_body, 400)
    )
}

impl ThreadsClient {
    pub fn from_config(cfg: &AppConfig) -> Result<Self> {
        let app_id =
            SecretStore::get(SecretKey::ThreadsAppId).ok_or_else(|| KanalCastError::Auth {
                platform: "threads".into(),
                message: "Missing THREADS_APP_ID secret.".into(),
            })?;
        let app_secret =
            SecretStore::get(SecretKey::ThreadsAppSecret).ok_or_else(|| KanalCastError::Auth {
                platform: "threads".into(),
                message: "Missing THREADS_APP_SECRET secret.".into(),
            })?;
        Ok(Self {
            http: api_client(),
            app_id,
            app_secret,
            user_id: cfg.threads_user_id.clone(),
        })
    }

    pub async fn from_config_async(cfg: &AppConfig) -> Result<Self> {
        let app_id = SecretStore::get_async(SecretKey::ThreadsAppId)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "threads".into(),
                message: "Missing THREADS_APP_ID secret.".into(),
            })?;
        let app_secret = SecretStore::get_async(SecretKey::ThreadsAppSecret)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "threads".into(),
                message: "Missing THREADS_APP_SECRET secret.".into(),
            })?;
        Ok(Self {
            http: api_client(),
            app_id,
            app_secret,
            user_id: cfg.threads_user_id.clone(),
        })
    }

    /// Threads OAuth requires a registered HTTPS redirect URI.
    pub fn build_auth_url(&self, https_redirect_uri: &str, state: &str) -> String {
        let mut url = url::Url::parse("https://threads.net/oauth/authorize")
            .expect("valid static Threads authorize URL");
        url.query_pairs_mut()
            .append_pair("client_id", &self.app_id)
            .append_pair("redirect_uri", https_redirect_uri)
            .append_pair("scope", THREADS_SCOPES)
            .append_pair("response_type", "code")
            .append_pair("state", state);
        url.to_string()
    }

    /// Exchanges OAuth code -> short-lived token -> 60-day long-lived Threads access token + user_id.
    pub async fn exchange_code_for_long_lived_with_meta(
        &self,
        code: &str,
        https_redirect_uri: &str,
    ) -> Result<(String, String, Option<u64>)> {
        let short_http = self
            .http
            .post("https://graph.threads.net/oauth/access_token")
            .form(&[
                ("client_id", self.app_id.as_str()),
                ("client_secret", self.app_secret.as_str()),
                ("grant_type", "authorization_code"),
                ("redirect_uri", https_redirect_uri),
                ("code", code),
            ])
            .send()
            .await?;
        let (short_status, short_headers, short_text, short_resp) =
            read_response_json_capped(short_http, 2 * 1024 * 1024, "threads").await?;

        if !short_status.is_success() {
            return Err(KanalCastError::Auth {
                platform: "threads".into(),
                message: format!(
                    "Threads code exchange failed ({short_status}){}: {}",
                    format_retry_after_suffix(&short_headers),
                    error_snippet(&short_text, 400)
                ),
            });
        }

        let short_token = short_resp["access_token"]
            .as_str()
            .ok_or_else(|| KanalCastError::Auth {
                platform: "threads".into(),
                message: format!(
                    "Threads code exchange failed: {}",
                    extract_safe_json_error(&short_resp)
                ),
            })?;
        let raw_short_uid = short_resp["user_id"]
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| {
                short_resp["user_id"]
                    .as_str()
                    .map(|s| s.trim().to_string())
            })
            .unwrap_or_default();
        let mut user_id = validate_numeric_id(&raw_short_uid, "THREADS_USER_ID")
            .map(String::from)
            .unwrap_or_default();

        // Meta Threads /access_token requires access_token as a query parameter (From<reqwest::Error>
        // strips URL query strings before logging or returning errors).
        let long_http = self
            .http
            .get("https://graph.threads.net/access_token")
            .query(&long_lived_exchange_params(
                self.app_secret.as_str(),
                short_token,
            ))
            .send()
            .await?;
        let (long_status, long_headers, long_text, long_resp) =
            read_response_json_capped(long_http, 2 * 1024 * 1024, "threads").await?;

        if !long_status.is_success() {
            return Err(KanalCastError::Auth {
                platform: "threads".into(),
                message: format!(
                    "{}{}",
                    format_long_lived_exchange_error(long_status, &long_text, &long_resp),
                    format_retry_after_suffix(&long_headers)
                ),
            });
        }

        let long_token = long_resp["access_token"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| KanalCastError::Auth {
                platform: "threads".into(),
                message: format!(
                    "Threads long-lived token exchange failed: {}",
                    extract_safe_json_error(&long_resp)
                ),
            })?;
        let expires_in = long_resp["expires_in"].as_u64().or(Some(60 * 86_400));

        if user_id.is_empty() {
            if let Ok((discovered_id, _)) = Self::discover_user_id_with_token(&long_token).await {
                user_id = discovered_id;
            }
        }

        Ok((long_token, user_id, expires_in))
    }

    /// Queries `GET https://graph.threads.net/v1.0/me?fields=id,username` with an existing
    /// Threads access token to auto-discover the numeric `THREADS_USER_ID` (no App ID/Secret needed).
    pub async fn discover_user_id_with_token(
        access_token: &str,
    ) -> Result<(String, Option<String>)> {
        let http = api_client();
        let resp_http = http
            .get(format!("{THREADS_API_BASE}/me"))
            .bearer_auth(access_token)
            .query(&[("fields", "id,username")])
            .send()
            .await?;
        let (status, headers, text, resp) =
            read_response_json_capped(resp_http, 512 * 1024, "threads").await?;
        if !status.is_success() || resp["error"].is_object() {
            return Err(KanalCastError::Auth {
                platform: "threads".into(),
                message: format!(
                    "Threads /me lookup failed ({status}{}): {}",
                    format_retry_after_suffix(&headers),
                    if resp.is_object() {
                        extract_safe_json_error(&resp)
                    } else {
                        error_snippet(&text, 300)
                    }
                ),
            });
        }
        let raw_id = resp["id"]
            .as_str()
            .map(|s| s.trim().to_string())
            .or_else(|| resp["id"].as_u64().map(|n| n.to_string()))
            .unwrap_or_default();
        let user_id = validate_numeric_id(&raw_id, "THREADS_USER_ID")?.to_string();
        let username = resp["username"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        Ok((user_id, username))
    }

    /// Extends an unexpired Threads long-lived token (must be >= 24h old) by another 60 days
    /// using only the stored `THREADS_ACCESS_TOKEN` (no App ID/Secret required).
    pub async fn refresh_long_lived_token_with_stored_token() -> Result<(String, Option<u64>)> {
        static REFRESH_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
        let _guard = REFRESH_LOCK
            .get_or_init(|| tokio::sync::Mutex::new(()))
            .lock()
            .await;

        let current = SecretStore::get_async(SecretKey::ThreadsAccessToken)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "threads".into(),
                message: "Missing THREADS_ACCESS_TOKEN. Run `kanalcast auth threads` first.".into(),
            })?;
        let http = api_client();
        let resp_http = http
            .get("https://graph.threads.net/refresh_access_token")
            .query(&refresh_token_params(&current))
            .send()
            .await?;
        let (status, headers, text, resp) =
            read_response_json_capped(resp_http, 2 * 1024 * 1024, "threads").await?;

        if !status.is_success() {
            return Err(KanalCastError::Auth {
                platform: "threads".into(),
                message: format!(
                    "Threads token refresh failed ({status}{}, token must be >=24h old and unexpired): {}",
                    format_retry_after_suffix(&headers),
                    error_snippet(&text, 400)
                ),
            });
        }

        let refreshed = resp["access_token"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| KanalCastError::Auth {
                platform: "threads".into(),
                message: format!(
                    "Threads token refresh failed (token must be >=24h old and unexpired): {}",
                    extract_safe_json_error(&resp)
                ),
            })?;
        let expires_in = resp["expires_in"].as_u64().or(Some(60 * 86_400));
        Ok((refreshed, expires_in))
    }

    /// Extends an unexpired Threads long-lived token (must be >= 24h old) by another 60 days.
    pub async fn refresh_long_lived_token(&self) -> Result<(String, Option<u64>)> {
        Self::refresh_long_lived_token_with_stored_token().await
    }

    async fn access_token(&self) -> Result<String> {
        SecretStore::get_async(SecretKey::ThreadsAccessToken)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "threads".into(),
                message: "Missing THREADS_ACCESS_TOKEN. Run `kanalcast auth threads` first.".into(),
            })
    }

    /// Publishes either a text-only Threads post (`public_video_url = None`, zero R2 needed)
    /// or a video Threads post (`public_video_url = Some(url)`, up to 5 min / 1 GB via R2 HTTPS URL).
    pub async fn publish_post(
        &self,
        public_video_url: Option<&str>,
        opts: &ThreadsOptions,
    ) -> Result<PublishOutcome> {
        let trimmed_uid = self.user_id.trim();
        if trimmed_uid.is_empty() {
            return Err(KanalCastError::Config(
                "THREADS_USER_ID is not configured.".into(),
            ));
        }
        let user_id = validate_numeric_id(trimmed_uid, "THREADS_USER_ID")?;
        let token = self.access_token().await?;
        let trimmed_text: String = opts.text.trim().chars().take(500).collect();

        if opts.attach_video && public_video_url.is_none() {
            return Err(KanalCastError::Validation(
                "Threads video post requires a public HTTPS video URL (configure Cloudflare R2 or uncheck video attachment for text-only post).".into(),
            ));
        }

        let is_video = opts.attach_video && public_video_url.is_some();
        if !is_video && trimmed_text.is_empty() {
            return Err(KanalCastError::Validation(
                "Threads text post cannot be empty.".into(),
            ));
        }
        let mut params = vec![
            (
                "media_type".to_string(),
                if is_video { "VIDEO" } else { "TEXT" }.to_string(),
            ),
            ("text".to_string(), trimmed_text),
        ];

        if let Some(url) = public_video_url.filter(|_| opts.attach_video) {
            let clean_url = validate_public_https_url(url, "Threads video_url")?;
            params.push(("video_url".into(), clean_url.to_string()));
        }
        if let Some(ref tag) = opts.topic_tag {
            let clean = tag.trim().trim_start_matches('#');
            if !clean.is_empty() {
                params.push(("topic_tag".into(), clean.chars().take(50).collect()));
            }
        }
        if !opts.reply_control.is_empty() {
            params.push(("reply_control".into(), opts.reply_control.clone()));
        }
        if opts.is_made_with_ai {
            params.push(("is_made_with_ai".into(), "true".to_string()));
        }

        // Step 1: Create Threads media container
        let create_http = self
            .http
            .post(format!("{THREADS_API_BASE}/{user_id}/threads"))
            .bearer_auth(&token)
            .form(&params)
            .send()
            .await?;
        let (create_status, create_headers, create_text, create_resp) =
            read_response_json_capped(create_http, MAX_THREADS_JSON_BYTES, "threads").await?;
        if !create_status.is_success() {
            let detail = if create_resp.is_object() {
                extract_safe_json_error(&create_resp)
            } else {
                error_snippet(&create_text, 280)
            };
            return Err(KanalCastError::PlatformApi {
                platform: "threads".into(),
                message: format!(
                    "Failed to create Threads container ({create_status}){}: {detail}",
                    format_retry_after_suffix(&create_headers)
                ),
            });
        }

        let creation_id_raw = create_resp["id"]
            .as_str()
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "threads".into(),
                message: format!(
                    "Failed to create Threads container: {}",
                    extract_safe_json_error(&create_resp)
                ),
            })?;
        let creation_id = validate_numeric_id(creation_id_raw, "Threads container ID")?.to_string();

        // Step 2: Wait for container readiness (fast for TEXT, poll up to ~3 min for VIDEO)
        if is_video {
            let mut finished = false;
            for _ in 0..36 {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let st_http = self
                    .http
                    .get(format!("{THREADS_API_BASE}/{creation_id}"))
                    .bearer_auth(&token)
                    .query(&[("fields", "status,error_message")])
                    .send()
                    .await?;
                let (st_status, st_headers, st_text, st_resp) =
                    read_response_json_capped(st_http, MAX_THREADS_JSON_BYTES, "threads").await?;
                if !st_status.is_success() || st_resp["error"].is_object() {
                    let detail = if st_resp.is_object() {
                        extract_safe_json_error(&st_resp)
                    } else {
                        error_snippet(&st_text, 280)
                    };
                    return Err(KanalCastError::PlatformApi {
                        platform: "threads".into(),
                        message: format!(
                            "Threads container status check failed ({st_status}){}: {detail}",
                            format_retry_after_suffix(&st_headers)
                        ),
                    });
                }
                match st_resp["status"].as_str().unwrap_or("IN_PROGRESS") {
                    "FINISHED" | "PUBLISHED" => {
                        finished = true;
                        break;
                    }
                    "ERROR" | "EXPIRED" => {
                        let msg = st_resp["error_message"]
                            .as_str()
                            .map(|s| error_snippet(s, 300))
                            .unwrap_or_else(|| extract_safe_json_error(&st_resp));
                        return Err(KanalCastError::PlatformApi {
                            platform: "threads".into(),
                            message: format!("Threads video container failed: {msg}"),
                        });
                    }
                    _ => continue,
                }
            }
            if !finished {
                return Err(KanalCastError::PlatformApi {
                    platform: "threads".into(),
                    message: format!(
                        "Timed out waiting for Threads video container '{creation_id}' to finish processing."
                    ),
                });
            }
        } else {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }

        // Step 3: Publish container
        let pub_http = self
            .http
            .post(format!("{THREADS_API_BASE}/{user_id}/threads_publish"))
            .bearer_auth(&token)
            .form(&[("creation_id", creation_id.as_str())])
            .send()
            .await?;
        let (pub_status, pub_headers, pub_text, pub_resp) =
            read_response_json_capped(pub_http, MAX_THREADS_JSON_BYTES, "threads").await?;
        if !pub_status.is_success() {
            let detail = if pub_resp.is_object() {
                extract_safe_json_error(&pub_resp)
            } else {
                error_snippet(&pub_text, 280)
            };
            return Err(KanalCastError::PlatformApi {
                platform: "threads".into(),
                message: format!(
                    "Threads publish failed ({pub_status}){}: {detail}",
                    format_retry_after_suffix(&pub_headers)
                ),
            });
        }

        let post_id_raw = pub_resp["id"]
            .as_str()
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "threads".into(),
                message: format!(
                    "Threads publish failed: {}",
                    extract_safe_json_error(&pub_resp)
                ),
            })?;
        let post_id = validate_numeric_id(post_id_raw, "Threads post ID")?.to_string();

        let perm: serde_json::Value = match self
            .http
            .get(format!("{THREADS_API_BASE}/{post_id}"))
            .bearer_auth(&token)
            .query(&[("fields", "permalink")])
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                read_response_json_capped(resp, 512 * 1024, "threads")
                    .await
                    .map(|(_, _, _, v)| v)
                    .unwrap_or_default()
            }
            _ => serde_json::Value::Null,
        };

        let release_url = perm["permalink"]
            .as_str()
            .and_then(|u| validate_https_url_hosts(u, &["threads.net", "threads.com"], "Threads permalink").ok())
            .map(|u| u.to_string())
            .unwrap_or_else(|| format!("https://www.threads.net/t/{post_id}"));

        // Publish sequential follow-up replies when multi-post thread chain items are present.
        // Never fail the whole PublishOutcome after the root post already succeeded, so retries
        // cannot create duplicate root posts.
        let mut notes = Vec::new();
        let mut parent_id = post_id.clone();
        let mut published_replies = 0usize;
        for raw_reply in &opts.extra_posts {
            let reply_text: String = raw_reply.trim().chars().take(500).collect();
            if reply_text.is_empty() {
                continue;
            }
            let reply_create_res = self
                .http
                .post(format!("{THREADS_API_BASE}/{user_id}/threads"))
                .bearer_auth(&token)
                .form(&[
                    ("media_type", "TEXT"),
                    ("text", reply_text.as_str()),
                    ("reply_to_id", parent_id.as_str()),
                ])
                .send()
                .await;
            let reply_create: serde_json::Value = match reply_create_res {
                Ok(resp) => match read_response_json_capped(resp, MAX_THREADS_JSON_BYTES, "threads").await {
                    Ok((_, _, _, v)) => v,
                    Err(e) => {
                        notes.push(format!(
                            "Reply #{} container decode failed: {e}",
                            published_replies + 2
                        ));
                        break;
                    }
                },
                Err(e) => {
                    notes.push(format!(
                        "Reply #{} container request failed: {}",
                        published_replies + 2,
                        format_reqwest_error(&e)
                    ));
                    break;
                }
            };
            let Some(reply_creation_id) = reply_create["id"]
                .as_str()
                .and_then(|id| validate_numeric_id(id, "Threads reply container").ok())
            else {
                notes.push(format!(
                    "Reply #{} container failed: {}",
                    published_replies + 2,
                    extract_safe_json_error(&reply_create)
                ));
                break;
            };
            tokio::time::sleep(Duration::from_secs(2)).await;
            let reply_pub_res = self
                .http
                .post(format!("{THREADS_API_BASE}/{user_id}/threads_publish"))
                .bearer_auth(&token)
                .form(&[("creation_id", reply_creation_id)])
                .send()
                .await;
            let reply_pub: serde_json::Value = match reply_pub_res {
                Ok(resp) => match read_response_json_capped(resp, MAX_THREADS_JSON_BYTES, "threads").await {
                    Ok((_, _, _, v)) => v,
                    Err(e) => {
                        notes.push(format!(
                            "Reply #{} publish decode failed: {e}",
                            published_replies + 2
                        ));
                        break;
                    }
                },
                Err(e) => {
                    notes.push(format!(
                        "Reply #{} publish request failed: {}",
                        published_replies + 2,
                        format_reqwest_error(&e)
                    ));
                    break;
                }
            };
            if let Some(next_id) = reply_pub["id"]
                .as_str()
                .and_then(|id| validate_numeric_id(id, "Threads reply post").ok())
            {
                parent_id = next_id.to_string();
                published_replies += 1;
            } else {
                notes.push(format!(
                    "Reply #{} publish failed: {}",
                    published_replies + 2,
                    extract_safe_json_error(&reply_pub)
                ));
                break;
            }
        }
        if published_replies > 0 {
            notes.push(format!(
                "Published {}-post Threads chain.",
                published_replies + 1
            ));
        }

        Ok(PublishOutcome {
            platform: Platform::Threads,
            remote_post_id: post_id,
            release_url,
            native_scheduled: false,
            notes,
        })
    }

    pub async fn sync_analytics(&self, limit: usize) -> Result<Vec<VideoMetricSnapshot>> {
        let trimmed_uid = self.user_id.trim();
        if trimmed_uid.is_empty() {
            return Ok(Vec::new());
        }
        let user_id = validate_numeric_id(trimmed_uid, "THREADS_USER_ID")?;
        let token = self.access_token().await?;
        let limit_str = limit.clamp(1, 25).to_string();
        let list_http = self
            .http
            .get(format!("{THREADS_API_BASE}/{user_id}/threads"))
            .bearer_auth(&token)
            .query(&[
                ("fields", "id,text,timestamp,media_type"),
                ("limit", limit_str.as_str()),
            ])
            .send()
            .await?;
        let (list_status, list_headers, list_text, list) =
            read_response_json_capped(list_http, MAX_THREADS_JSON_BYTES, "threads").await?;
        if !list_status.is_success() || list["error"].is_object() {
            return Err(KanalCastError::PlatformApi {
                platform: "threads".into(),
                message: format!(
                    "Threads list failed ({list_status}){}: {}",
                    format_retry_after_suffix(&list_headers),
                    error_snippet(&list_text, 400)
                ),
            });
        }

        let mut out = Vec::new();
        for item in list["data"].as_array().cloned().unwrap_or_default() {
            let id_raw = item["id"].as_str().unwrap_or_default();
            let Ok(id_clean) = validate_numeric_id(id_raw, "Threads media ID") else {
                continue;
            };
            let id = id_clean.to_string();
            let title: String = item["text"]
                .as_str()
                .unwrap_or("Threads Post")
                .lines()
                .next()
                .unwrap_or("Threads Post")
                .chars()
                .take(80)
                .collect();
            let published_at = item["timestamp"]
                .as_str()
                .and_then(crate::platforms::parse_platform_timestamp)
                .unwrap_or_else(Utc::now);

            let insights: serde_json::Value = match self
                .http
                .get(format!("{THREADS_API_BASE}/{id}/insights"))
                .bearer_auth(&token)
                .query(&[("metric", "views,likes,replies,reposts,quotes")])
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => {
                    read_response_json_capped(resp, 1024 * 1024, "threads")
                        .await
                        .map(|(_, _, _, v)| v)
                        .unwrap_or_default()
                }
                _ => serde_json::Value::Null,
            };

            let mut views = 0u64;
            let mut likes = 0u64;
            let mut replies = 0u64;
            let mut shares = 0u64;
            for m in insights["data"].as_array().cloned().unwrap_or_default() {
                let val = m["values"][0]["value"].as_u64().unwrap_or(0);
                match m["name"].as_str().unwrap_or("") {
                    "views" => views = val,
                    "likes" => likes = val,
                    "replies" => replies = val,
                    "reposts" | "quotes" => shares += val,
                    _ => {}
                }
            }

            out.push(VideoMetricSnapshot {
                id: format!("th_{}_{}", id, Utc::now().format("%Y%m%d")),
                platform: Platform::Threads,
                remote_post_id: id,
                title,
                published_at,
                captured_at: Utc::now(),
                views,
                likes,
                comments: replies,
                shares,
                saves: 0,
                reach: views,
                watch_time_minutes: 0.0,
                avg_view_duration_sec: 0.0,
                avg_view_percentage: 0.0,
                duration_sec: 0.0,
                subs_gained: 0,
                traffic_sources: HashMap::new(),
                retention_curve: Vec::new(),
            });
        }
        Ok(out)
    }
}

/// Splits a Threads draft separated by lines containing only `---` into `(root_post, reply_posts)`.
pub fn split_thread_posts(raw: &str) -> (String, Vec<String>) {
    let mut parts: Vec<String> = Vec::new();
    let mut buf: Vec<&str> = Vec::new();
    for line in raw.lines() {
        if line.trim() == "---" {
            let chunk = buf.join("\n").trim().to_string();
            if !chunk.is_empty() {
                parts.push(chunk);
            }
            buf.clear();
        } else {
            buf.push(line);
        }
    }
    let tail = buf.join("\n").trim().to_string();
    if !tail.is_empty() {
        parts.push(tail);
    }
    if parts.is_empty() {
        (String::new(), Vec::new())
    } else {
        let first = parts.remove(0);
        (first, parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_auth_url_contains_required_scopes_and_https_redirect() {
        let client = ThreadsClient {
            http: reqwest::Client::new(),
            app_id: "123456789".into(),
            app_secret: "secret".into(),
            user_id: "987654321".into(),
        };
        let url = client.build_auth_url("https://example.com/callback", "state-xyz");
        assert!(url.starts_with("https://threads.net/oauth/authorize?"));
        assert!(url.contains("client_id=123456789"));
        assert!(url.contains("threads_content_publish"));
        assert!(url.contains("threads_manage_insights"));
        assert!(url.contains("state=state-xyz"));
    }

    #[test]
    fn split_thread_posts_handles_chain_separator() {
        let (root, extra) = split_thread_posts("Post satu.\n---\nPost dua.\n---\nPost tiga.");
        assert_eq!(root, "Post satu.");
        assert_eq!(extra, vec!["Post dua.", "Post tiga."]);
    }

    #[test]
    fn threads_token_exchange_and_refresh_pass_access_token_in_query_params() {
        let exch = long_lived_exchange_params("sec-123", "  THshortToken  ");
        assert_eq!(
            exch,
            [
                ("grant_type", "th_exchange_token"),
                ("client_secret", "sec-123"),
                ("access_token", "THshortToken"),
            ]
        );
        let refr = refresh_token_params("  THlongToken  ");
        assert_eq!(
            refr,
            [
                ("grant_type", "th_refresh_token"),
                ("access_token", "THlongToken"),
            ]
        );

        let body = r#"{"error":{"message":"Session key invalid","code":452,"error_subcode":4279019}}"#;
        let parsed: serde_json::Value = serde_json::from_str(body).unwrap();
        let msg = format_long_lived_exchange_error(
            reqwest::StatusCode::BAD_REQUEST,
            body,
            &parsed,
        );
        assert!(msg.contains("Website permissions -> Invites"));
    }
}
