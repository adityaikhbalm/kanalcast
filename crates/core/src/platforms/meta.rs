use crate::config::{AppConfig, SecretKey, SecretStore};
use crate::error::{KanalCastError, Result};
use crate::http::{
    api_client, error_snippet, extract_safe_json_error, format_reqwest_error,
    format_retry_after_suffix, read_response_json_capped, read_response_text_capped,
    upload_client, validate_https_url_hosts, validate_numeric_id, validate_public_https_url,
};
use crate::models::{
    FacebookOptions, InstagramOptions, Platform, PublishOutcome, VideoMetricSnapshot,
};
use chrono::Utc;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const MAX_META_JSON_BYTES: usize = 4 * 1024 * 1024; // 4 MiB

#[derive(Debug, Clone, Default, Serialize)]
pub struct MetaDiscoveryResult {
    pub page_id: Option<String>,
    pub page_name: Option<String>,
    pub ig_user_id: Option<String>,
    pub ig_username: Option<String>,
    pub pages_found: usize,
    pub diagnostic: Option<String>,
}

pub const META_GRAPH_VERSION: &str = "v25.0";

/// Video media source for Meta Graph API uploads:
/// - `LocalFile`: direct binary upload to `rupload.facebook.com` / `graph-video.facebook.com` (zero Cloudflare R2 required)
/// - `PublicUrl`: HTTPS pull ingestion (used by headless GitHub Actions cron jobs via Cloudflare R2)
pub enum MediaSource<'a> {
    LocalFile(&'a Path),
    PublicUrl(&'a str),
}

const META_SCOPES: &str = "pages_show_list,pages_read_engagement,pages_manage_posts,\
                           pages_manage_engagement,read_insights,instagram_basic,\
                           instagram_content_publish,instagram_manage_insights,\
                           instagram_manage_comments,business_management";

pub struct MetaClient {
    http: reqwest::Client,
    upload_http: reqwest::Client,
    app_id: String,
    app_secret: String,
    page_id: String,
    ig_user_id: String,
}

impl MetaClient {
    pub fn from_config(cfg: &AppConfig) -> Result<Self> {
        let app_id =
            SecretStore::get(SecretKey::MetaAppId).ok_or_else(|| KanalCastError::Auth {
                platform: "meta".into(),
                message: "Missing META_APP_ID secret.".into(),
            })?;
        let app_secret =
            SecretStore::get(SecretKey::MetaAppSecret).ok_or_else(|| KanalCastError::Auth {
                platform: "meta".into(),
                message: "Missing META_APP_SECRET secret.".into(),
            })?;
        Ok(Self {
            http: api_client(),
            upload_http: upload_client(),
            app_id,
            app_secret,
            page_id: cfg.meta_page_id.clone(),
            ig_user_id: cfg.meta_ig_user_id.clone(),
        })
    }

    pub async fn from_config_async(cfg: &AppConfig) -> Result<Self> {
        let app_id = SecretStore::get_async(SecretKey::MetaAppId)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "meta".into(),
                message: "Missing META_APP_ID secret.".into(),
            })?;
        let app_secret = SecretStore::get_async(SecretKey::MetaAppSecret)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "meta".into(),
                message: "Missing META_APP_SECRET secret.".into(),
            })?;
        Ok(Self {
            http: api_client(),
            upload_http: upload_client(),
            app_id,
            app_secret,
            page_id: cfg.meta_page_id.clone(),
            ig_user_id: cfg.meta_ig_user_id.clone(),
        })
    }

    pub fn build_auth_url(&self, redirect_uri: &str, state: &str) -> String {
        let mut url =
            url::Url::parse(&format!("https://www.facebook.com/{META_GRAPH_VERSION}/dialog/oauth"))
                .expect("valid static Meta OAuth URL");
        url.query_pairs_mut()
            .append_pair("client_id", &self.app_id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("state", state)
            .append_pair("scope", META_SCOPES);
        url.to_string()
    }

    /// Exchanges OAuth code -> short-lived token -> 60-day long-lived user access token.
    pub async fn exchange_code_for_long_lived_with_meta(
        &self,
        code: &str,
        redirect_uri: &str,
    ) -> Result<(String, Option<u64>)> {
        // Use POST form bodies instead of GET query params so client_secret, code, and tokens
        // never appear in URL query strings (RFC 6749 / RFC 6750).
        let short_http = self
            .http
            .post(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/oauth/access_token"
            ))
            .form(&[
                ("client_id", self.app_id.as_str()),
                ("client_secret", self.app_secret.as_str()),
                ("redirect_uri", redirect_uri),
                ("code", code),
            ])
            .send()
            .await?;
        let (short_status, short_headers, short_text, short_resp) =
            read_response_json_capped(short_http, 2 * 1024 * 1024, "meta").await?;
        if !short_status.is_success() {
            let detail = if short_resp.is_object() {
                extract_safe_json_error(&short_resp)
            } else {
                error_snippet(&short_text, 280)
            };
            return Err(KanalCastError::Auth {
                platform: "meta".into(),
                message: format!(
                    "Meta code exchange failed ({short_status}){}: {detail}",
                    format_retry_after_suffix(&short_headers)
                ),
            });
        }

        let short_token = short_resp["access_token"]
            .as_str()
            .ok_or_else(|| KanalCastError::Auth {
                platform: "meta".into(),
                message: format!(
                    "Meta code exchange failed: {}",
                    extract_safe_json_error(&short_resp)
                ),
            })?;

        let long_http = self
            .http
            .post(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/oauth/access_token"
            ))
            .form(&[
                ("grant_type", "fb_exchange_token"),
                ("client_id", self.app_id.as_str()),
                ("client_secret", self.app_secret.as_str()),
                ("fb_exchange_token", short_token),
            ])
            .send()
            .await?;
        let (long_status, long_headers, long_text, long_resp) =
            read_response_json_capped(long_http, 2 * 1024 * 1024, "meta").await?;
        if !long_status.is_success() {
            let detail = if long_resp.is_object() {
                extract_safe_json_error(&long_resp)
            } else {
                error_snippet(&long_text, 280)
            };
            return Err(KanalCastError::Auth {
                platform: "meta".into(),
                message: format!(
                    "Meta long-lived token exchange failed ({long_status}){}: {detail}",
                    format_retry_after_suffix(&long_headers)
                ),
            });
        }

        let token = long_resp["access_token"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| KanalCastError::Auth {
                platform: "meta".into(),
                message: format!(
                    "Meta long-lived token exchange failed: {}",
                    extract_safe_json_error(&long_resp)
                ),
            })?;
        let expires_in = long_resp["expires_in"].as_u64().or(Some(60 * 86_400));
        Ok((token, expires_in))
    }

    /// Detailed lookup of the user's Facebook Page ID and linked Instagram Professional
    /// (Business or Creator) Account ID via Graph API `me/accounts` using only an access token
    /// (no `META_APP_ID` / `META_APP_SECRET` required).
    pub async fn discover_page_and_ig_ids_with_token(access_token: &str) -> MetaDiscoveryResult {
        let http = api_client();
        let (status, text, resp) = match http
            .get(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/me/accounts"
            ))
            .bearer_auth(access_token)
            .query(&[(
                "fields",
                "id,name,instagram_business_account{id,username},connected_instagram_account{id,username}",
            )])
            .send()
            .await
        {
            Ok(r) => match read_response_json_capped(r, MAX_META_JSON_BYTES, "meta").await {
                Ok((st, _, body, v)) => (st, body, v),
                Err(e) => {
                    return MetaDiscoveryResult {
                        diagnostic: Some(format!(
                            "Failed to parse Meta /me/accounts response: {e}"
                        )),
                        ..Default::default()
                    };
                }
            },
            Err(e) => {
                return MetaDiscoveryResult {
                    diagnostic: Some(format!(
                        "Meta /me/accounts request failed: {}",
                        format_reqwest_error(&e)
                    )),
                    ..Default::default()
                };
            }
        };

        if !status.is_success() && !resp["error"].is_object() {
            return MetaDiscoveryResult {
                diagnostic: Some(format!(
                    "Meta /me/accounts failed ({status}): {}",
                    error_snippet(&text, 240)
                )),
                ..Default::default()
            };
        }

        parse_meta_discovery_json(&resp)
    }

    /// Detailed lookup of the user's Facebook Page ID and linked Instagram Professional
    /// (Business or Creator) Account ID via Graph API `me/accounts`.
    /// Queries both `instagram_business_account` and `connected_instagram_account` and returns
    /// an actionable diagnostic when Meta returns an error or empty page list.
    pub async fn discover_page_and_ig_ids_detailed(
        &self,
        access_token: &str,
    ) -> MetaDiscoveryResult {
        Self::discover_page_and_ig_ids_with_token(access_token).await
    }

    /// Best-effort lookup of the user's Facebook Page ID and linked Instagram Business Account ID
    /// right after OAuth login so users do not need to hunt them down manually in Graph Explorer.
    pub async fn discover_page_and_ig_ids(
        &self,
        access_token: &str,
    ) -> (Option<String>, Option<String>) {
        let d = self.discover_page_and_ig_ids_detailed(access_token).await;
        (d.page_id, d.ig_user_id)
    }

    async fn access_token(&self) -> Result<String> {
        SecretStore::get_async(SecretKey::MetaAccessToken)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "meta".into(),
                message: "Missing META_ACCESS_TOKEN. Run `kanalcast auth meta` first.".into(),
            })
    }

    /// Resolves Page Access Token from the stored User/System Access Token.
    async fn resolve_page_token(&self, user_token: &str) -> Result<String> {
        if self.page_id.trim().is_empty() {
            return Err(KanalCastError::Config(
                "META_PAGE_ID is not configured. Open Settings -> Accounts and auto-detect or enter your Facebook Page ID.".into(),
            ));
        }
        let page_id = validate_numeric_id(&self.page_id, "META_PAGE_ID")?;
        let http_resp = self
            .http
            .get(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/{page_id}"
            ))
            .bearer_auth(user_token)
            .query(&[("fields", "access_token")])
            .send()
            .await?;
        let (status, headers, text, resp) =
            read_response_json_capped(http_resp, MAX_META_JSON_BYTES, "facebook").await?;
        if !status.is_success() || resp["error"].is_object() {
            return Err(KanalCastError::PlatformApi {
                platform: "facebook".into(),
                message: format!(
                    "Failed to resolve Facebook Page token ({status}){}: {}",
                    format_retry_after_suffix(&headers),
                    error_snippet(&text, 400)
                ),
            });
        }

        resp["access_token"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "facebook".into(),
                message: format!(
                    "Meta Graph API did not return a Page Access Token for Page '{page_id}'. Verify pages_manage_posts/pages_manage_engagement permissions: {}",
                    extract_safe_json_error(&resp)
                ),
            })
    }

    async fn post_facebook_first_comment(
        &self,
        page_token: &str,
        video_id: &str,
        comment: Option<&str>,
        native_scheduled: bool,
        notes: &mut Vec<String>,
    ) {
        let Some(raw) = comment else {
            return;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        if native_scheduled {
            notes.push(
                "FB first comment skipped for native scheduled posts (available on immediate publish)."
                    .into(),
            );
            return;
        }
        let c_resp = self
            .http
            .post(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/{video_id}/comments"
            ))
            .bearer_auth(page_token)
            .form(&[("message", trimmed)])
            .send()
            .await;
        match c_resp {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => {
                let txt = read_response_text_capped(r, 512 * 1024, "facebook")
                    .await
                    .unwrap_or_default();
                notes.push(format!(
                    "FB first comment skipped: {}",
                    error_snippet(&txt, 160)
                ));
            }
            Err(e) => notes.push(format!(
                "FB first comment skipped: {}",
                format_reqwest_error(&e)
            )),
        }
    }

    /// Publishes an Instagram Reel via the official Meta Graph Container workflow.
    /// - `MediaSource::LocalFile`: direct binary resumable upload to `rupload.facebook.com` (no R2 needed)
    /// - `MediaSource::PublicUrl`: HTTPS `video_url` pull (used for headless GitHub Actions cron)
    pub async fn publish_instagram_reel(
        &self,
        source: MediaSource<'_>,
        opts: &InstagramOptions,
    ) -> Result<PublishOutcome> {
        if self.ig_user_id.trim().is_empty() {
            return Err(KanalCastError::Config(
                "META_IG_USER_ID is not configured.".into(),
            ));
        }
        let ig_user_id = validate_numeric_id(&self.ig_user_id, "META_IG_USER_ID")?;
        let token = self.access_token().await?;

        // Step 1: Create REELS container (resumable binary upload or HTTPS video_url)
        let mut params = vec![
            ("media_type".to_string(), "REELS".to_string()),
            ("caption".to_string(), opts.caption.clone()),
            (
                "share_to_feed".to_string(),
                opts.share_to_feed.to_string(),
            ),
        ];

        match source {
            MediaSource::LocalFile(_) => {
                params.push(("upload_type".into(), "resumable".into()));
            }
            MediaSource::PublicUrl(url) => {
                let clean_url = validate_public_https_url(url, "Instagram video_url")?;
                params.push(("video_url".into(), clean_url.to_string()));
            }
        }

        if let Some(ref cover) = opts.cover_url {
            let trimmed = cover.trim();
            if !trimmed.is_empty() {
                let parsed = validate_public_https_url(trimmed, "Instagram cover_url")?;
                params.push(("cover_url".into(), parsed.to_string()));
            }
        } else if let Some(ms) = opts.thumb_offset_ms {
            params.push(("thumb_offset".into(), ms.to_string()));
        }
        if opts.is_ai_generated {
            params.push(("is_ai_generated".into(), "true".into()));
        }
        if opts.is_trial_reel {
            params.push((
                "trial_params".into(),
                serde_json::json!({ "graduation_strategy": "MANUAL" }).to_string(),
            ));
        }

        let create_http = self
            .http
            .post(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/{ig_user_id}/media"
            ))
            .bearer_auth(&token)
            .form(&params)
            .send()
            .await?;
        let (create_status, create_headers, create_text, create_resp) =
            read_response_json_capped(create_http, MAX_META_JSON_BYTES, "instagram").await?;
        if !create_status.is_success() {
            let detail = if create_resp.is_object() {
                extract_safe_json_error(&create_resp)
            } else {
                error_snippet(&create_text, 280)
            };
            return Err(KanalCastError::PlatformApi {
                platform: "instagram".into(),
                message: format!(
                    "Failed to create IG container ({create_status}){}: {detail}",
                    format_retry_after_suffix(&create_headers)
                ),
            });
        }

        let creation_id_raw = create_resp["id"]
            .as_str()
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "instagram".into(),
                message: format!(
                    "Failed to create IG container: {}",
                    extract_safe_json_error(&create_resp)
                ),
            })?;
        let creation_id = validate_numeric_id(creation_id_raw, "IG container ID")?.to_string();

        // Step 1b: Direct binary upload to rupload.facebook.com when using a local file
        if let MediaSource::LocalFile(path) = source {
            let upload_uri_raw = create_resp["uri"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| {
                    format!("https://rupload.facebook.com/ig-api-upload/{META_GRAPH_VERSION}/{creation_id}")
                });
            let upload_uri = validate_https_url_hosts(
                &upload_uri_raw,
                &["facebook.com"],
                "Instagram rupload URL",
            )?
            .to_string();
            let file_size = tokio::fs::metadata(path).await?.len();
            if file_size == 0 {
                return Err(KanalCastError::Validation("Video file is empty.".into()));
            }
            let file = tokio::fs::File::open(path).await?;
            let xfer = self
                .upload_http
                .post(&upload_uri)
                .header("Authorization", format!("OAuth {token}"))
                .header("offset", "0")
                .header("file_size", file_size.to_string())
                .header("Content-Type", "application/octet-stream")
                .header(reqwest::header::CONTENT_LENGTH, file_size)
                .body(reqwest::Body::from(file))
                .send()
                .await?;
            if !xfer.status().is_success() {
                let st = xfer.status();
                let retry_suffix = format_retry_after_suffix(xfer.headers());
                let text = read_response_text_capped(xfer, 512 * 1024, "instagram")
                    .await
                    .unwrap_or_default();
                return Err(KanalCastError::PlatformApi {
                    platform: "instagram".into(),
                    message: format!(
                        "IG direct rupload failed ({st}){retry_suffix}: {}",
                        error_snippet(&text, 300)
                    ),
                });
            }
        }

        // Step 2: Poll container until FINISHED (up to ~4 minutes)
        let mut finished = false;
        for _ in 0..48 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let status_http = self
                .http
                .get(format!(
                    "https://graph.facebook.com/{META_GRAPH_VERSION}/{creation_id}"
                ))
                .bearer_auth(&token)
                .query(&[("fields", "status_code,status")])
                .send()
                .await?;
            let (http_status, status_headers, status_text, status_resp) =
                read_response_json_capped(status_http, MAX_META_JSON_BYTES, "instagram").await?;
            if !http_status.is_success() || status_resp["error"].is_object() {
                let detail = if status_resp.is_object() {
                    extract_safe_json_error(&status_resp)
                } else {
                    error_snippet(&status_text, 280)
                };
                return Err(KanalCastError::PlatformApi {
                    platform: "instagram".into(),
                    message: format!(
                        "IG container status check failed ({http_status}){}: {detail}",
                        format_retry_after_suffix(&status_headers)
                    ),
                });
            }

            match status_resp["status_code"].as_str().unwrap_or("IN_PROGRESS") {
                "FINISHED" | "PUBLISHED" => {
                    finished = true;
                    break;
                }
                "ERROR" | "EXPIRED" => {
                    let status_detail = status_resp["status"]
                        .as_str()
                        .map(|s| error_snippet(s, 300))
                        .unwrap_or_else(|| extract_safe_json_error(&status_resp));
                    return Err(KanalCastError::PlatformApi {
                        platform: "instagram".into(),
                        message: format!(
                            "IG media container processing failed: {status_detail}"
                        ),
                    });
                }
                _ => continue,
            }
        }
        if !finished {
            return Err(KanalCastError::PlatformApi {
                platform: "instagram".into(),
                message: format!(
                    "Timed out waiting for Instagram container '{creation_id}' to finish processing."
                ),
            });
        }

        // Step 3: Publish container
        let pub_http = self
            .http
            .post(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/{ig_user_id}/media_publish"
            ))
            .bearer_auth(&token)
            .form(&[("creation_id", creation_id.as_str())])
            .send()
            .await?;
        let (pub_status, pub_headers, pub_text, pub_resp) =
            read_response_json_capped(pub_http, MAX_META_JSON_BYTES, "instagram").await?;
        if !pub_status.is_success() {
            let detail = if pub_resp.is_object() {
                extract_safe_json_error(&pub_resp)
            } else {
                error_snippet(&pub_text, 280)
            };
            return Err(KanalCastError::PlatformApi {
                platform: "instagram".into(),
                message: format!(
                    "IG media_publish failed ({pub_status}){}: {detail}",
                    format_retry_after_suffix(&pub_headers)
                ),
            });
        }

        let media_id_raw = pub_resp["id"]
            .as_str()
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "instagram".into(),
                message: format!(
                    "IG media_publish failed: {}",
                    extract_safe_json_error(&pub_resp)
                ),
            })?;
        let media_id = validate_numeric_id(media_id_raw, "IG media ID")?.to_string();

        let perm_resp: serde_json::Value = match self
            .http
            .get(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/{media_id}"
            ))
            .bearer_auth(&token)
            .query(&[("fields", "permalink")])
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                read_response_json_capped(resp, 512 * 1024, "instagram")
                    .await
                    .map(|(_, _, _, v)| v)
                    .unwrap_or_default()
            }
            _ => serde_json::Value::Null,
        };

        let permalink = perm_resp["permalink"]
            .as_str()
            .and_then(|u| validate_https_url_hosts(u, &["instagram.com", "facebook.com"], "IG permalink").ok())
            .map(|u| u.to_string())
            .unwrap_or_else(|| format!("https://www.instagram.com/reel/{media_id}/"));

        let mut notes = Vec::new();
        if let Some(ref comment) = opts.first_comment {
            let trimmed = comment.trim();
            if !trimmed.is_empty() {
                let c_resp = self
                    .http
                    .post(format!(
                        "https://graph.facebook.com/{META_GRAPH_VERSION}/{media_id}/comments"
                    ))
                    .bearer_auth(&token)
                    .form(&[("message", trimmed)])
                    .send()
                    .await;
                match c_resp {
                    Ok(r) if r.status().is_success() => {}
                    Ok(r) => {
                        let txt = read_response_text_capped(r, 512 * 1024, "instagram")
                            .await
                            .unwrap_or_default();
                        notes.push(format!("IG first comment skipped: {}", error_snippet(&txt, 160)));
                    }
                    Err(e) => notes.push(format!("IG first comment skipped: {}", format_reqwest_error(&e))),
                }
            }
        }

        Ok(PublishOutcome {
            platform: Platform::Instagram,
            remote_post_id: media_id,
            release_url: permalink,
            native_scheduled: false,
            notes,
        })
    }

    /// Publishes a Facebook Page Video or Reel with native `scheduled_publish_time` support.
    /// - `MediaSource::LocalFile`: direct binary upload to `rupload.facebook.com` / `graph-video.facebook.com` (no R2 needed)
    /// - `MediaSource::PublicUrl`: HTTPS `file_url` pull (used for headless GitHub Actions cron)
    pub async fn publish_facebook_video(
        &self,
        source: MediaSource<'_>,
        opts: &FacebookOptions,
    ) -> Result<PublishOutcome> {
        if let Some(sched) = opts.scheduled_publish_time {
            let now = Utc::now();
            let min_sched = now + chrono::Duration::minutes(10);
            let max_days = if opts.as_reel { 29 } else { 180 };
            let max_sched = now + chrono::Duration::days(max_days);
            if sched < min_sched || sched > max_sched {
                return Err(KanalCastError::Validation(format!(
                    "Facebook native schedule must be between 10 minutes and {max_days} days in the future."
                )));
            }
        }
        if self.page_id.trim().is_empty() {
            return Err(KanalCastError::Config(
                "META_PAGE_ID is not configured. Open Settings -> Accounts and auto-detect or enter your Facebook Page ID.".into(),
            ));
        }
        let page_id = validate_numeric_id(&self.page_id, "META_PAGE_ID")?;
        let user_token = self.access_token().await?;
        let page_token = self.resolve_page_token(&user_token).await?;

        if opts.as_reel {
            // Facebook Reels API (3-phase start -> transfer via binary or file_url -> finish)
            let start_http = self
                .http
                .post(format!(
                    "https://graph.facebook.com/{META_GRAPH_VERSION}/{page_id}/video_reels"
                ))
                .bearer_auth(&page_token)
                .form(&[("upload_phase", "start")])
                .send()
                .await?;
            let (start_st, start_headers, start_text, start) =
                read_response_json_capped(start_http, MAX_META_JSON_BYTES, "facebook").await?;
            if !start_st.is_success() {
                let detail = if start.is_object() {
                    extract_safe_json_error(&start)
                } else {
                    error_snippet(&start_text, 280)
                };
                return Err(KanalCastError::PlatformApi {
                    platform: "facebook".into(),
                    message: format!(
                        "FB Reel start failed ({start_st}){}: {detail}",
                        format_retry_after_suffix(&start_headers)
                    ),
                });
            }

            let video_id_raw = start["video_id"]
                .as_str()
                .ok_or_else(|| KanalCastError::PlatformApi {
                    platform: "facebook".into(),
                    message: format!("FB Reel start failed: {}", extract_safe_json_error(&start)),
                })?;
            let video_id = validate_numeric_id(video_id_raw, "FB Reel video ID")?.to_string();
            let upload_url_raw = start["upload_url"]
                .as_str()
                .ok_or_else(|| KanalCastError::PlatformApi {
                    platform: "facebook".into(),
                    message: "FB Reel start did not return upload_url".into(),
                })?;
            let upload_url = validate_https_url_hosts(
                upload_url_raw,
                &["facebook.com"],
                "Facebook Reel upload URL",
            )?
            .to_string();

            let xfer = match source {
                MediaSource::LocalFile(path) => {
                    let file_size = tokio::fs::metadata(path).await?.len();
                    if file_size == 0 {
                        return Err(KanalCastError::Validation("Video file is empty.".into()));
                    }
                    let file = tokio::fs::File::open(path).await?;
                    self.upload_http
                        .post(&upload_url)
                        .header("Authorization", format!("OAuth {page_token}"))
                        .header("offset", "0")
                        .header("file_size", file_size.to_string())
                        .header("Content-Type", "application/octet-stream")
                        .header(reqwest::header::CONTENT_LENGTH, file_size)
                        .body(reqwest::Body::from(file))
                        .send()
                        .await?
                }
                MediaSource::PublicUrl(url) => {
                    let clean_url = validate_public_https_url(url, "Facebook Reel file_url")?;
                    self.upload_http
                        .post(&upload_url)
                        .header("Authorization", format!("OAuth {page_token}"))
                        .header("file_url", clean_url.as_str())
                        .send()
                        .await?
                }
            };
            if !xfer.status().is_success() {
                let st = xfer.status();
                let retry_suffix = format_retry_after_suffix(xfer.headers());
                let text = read_response_text_capped(xfer, 512 * 1024, "facebook")
                    .await
                    .unwrap_or_default();
                return Err(KanalCastError::PlatformApi {
                    platform: "facebook".into(),
                    message: format!(
                        "FB Reel transfer failed ({st}){retry_suffix}: {}",
                        error_snippet(&text, 300)
                    ),
                });
            }

            let mut finish_params = vec![
                ("upload_phase".to_string(), "finish".to_string()),
                ("video_id".to_string(), video_id.clone()),
                ("description".to_string(), opts.description.clone()),
                ("title".to_string(), opts.title.clone()),
            ];
            let native_scheduled = if let Some(sched) = opts.scheduled_publish_time {
                finish_params.push(("video_state".into(), "SCHEDULED".into()));
                finish_params.push((
                    "scheduled_publish_time".into(),
                    sched.timestamp().to_string(),
                ));
                true
            } else {
                finish_params.push(("video_state".into(), "PUBLISHED".into()));
                false
            };

            let fin_http = self
                .http
                .post(format!(
                    "https://graph.facebook.com/{META_GRAPH_VERSION}/{page_id}/video_reels"
                ))
                .bearer_auth(&page_token)
                .form(&finish_params)
                .send()
                .await?;
            let (fin_st, fin_headers, fin_text, fin) =
                read_response_json_capped(fin_http, MAX_META_JSON_BYTES, "facebook").await?;

            if !fin_st.is_success() || fin["error"].is_object() {
                let detail = if fin.is_object() {
                    extract_safe_json_error(&fin)
                } else {
                    error_snippet(&fin_text, 280)
                };
                return Err(KanalCastError::PlatformApi {
                    platform: "facebook".into(),
                    message: format!(
                        "FB Reel finish failed ({fin_st}){}: {detail}",
                        format_retry_after_suffix(&fin_headers)
                    ),
                });
            }

            let mut notes = Vec::new();
            self.post_facebook_first_comment(
                &page_token,
                &video_id,
                opts.first_comment.as_deref(),
                native_scheduled,
                &mut notes,
            )
            .await;

            return Ok(PublishOutcome {
                platform: Platform::Facebook,
                release_url: format!("https://www.facebook.com/reel/{video_id}"),
                remote_post_id: video_id,
                native_scheduled,
                notes,
            });
        }

        // Standard Facebook Page Video endpoint with native scheduling
        let (resp, native_scheduled): (serde_json::Value, bool) = match source {
            MediaSource::LocalFile(path) => {
                let file_size = tokio::fs::metadata(path).await?.len();
                if file_size == 0 {
                    return Err(KanalCastError::Validation("Video file is empty.".into()));
                }
                let file = tokio::fs::File::open(path).await?;
                let filename = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("video.mp4")
                    .to_string();
                let mut form = reqwest::multipart::Form::new()
                    .text("title", opts.title.clone())
                    .text("description", opts.description.clone())
                    .part(
                        "source",
                        reqwest::multipart::Part::stream_with_length(
                            reqwest::Body::from(file),
                            file_size,
                        )
                        .file_name(filename)
                        .mime_str("video/mp4")
                        .map_err(|e| KanalCastError::Media(e.to_string()))?,
                    );
                let native = if let Some(sched) = opts.scheduled_publish_time {
                    form = form
                        .text("published", "false")
                        .text("scheduled_publish_time", sched.timestamp().to_string());
                    true
                } else {
                    form = form.text("published", "true");
                    false
                };
                let http_resp = self
                    .upload_http
                    .post(format!(
                        "https://graph-video.facebook.com/{META_GRAPH_VERSION}/{page_id}/videos"
                    ))
                    .bearer_auth(&page_token)
                    .multipart(form)
                    .send()
                    .await?;
                let (st, headers, raw, json) =
                    read_response_json_capped(http_resp, MAX_META_JSON_BYTES, "facebook").await?;
                if !st.is_success() {
                    let detail = if json.is_object() {
                        extract_safe_json_error(&json)
                    } else {
                        error_snippet(&raw, 280)
                    };
                    return Err(KanalCastError::PlatformApi {
                        platform: "facebook".into(),
                        message: format!(
                            "FB video publish failed ({st}){}: {detail}",
                            format_retry_after_suffix(&headers)
                        ),
                    });
                }
                (json, native)
            }
            MediaSource::PublicUrl(url) => {
                let clean_url = validate_public_https_url(url, "Facebook video file_url")?;
                let mut body = serde_json::json!({
                    "file_url": clean_url.as_str(),
                    "title": opts.title,
                    "description": opts.description,
                });
                let native = if let Some(sched) = opts.scheduled_publish_time {
                    body["published"] = serde_json::json!(false);
                    body["scheduled_publish_time"] = serde_json::json!(sched.timestamp());
                    true
                } else {
                    body["published"] = serde_json::json!(true);
                    false
                };
                let http_resp = self
                    .http
                    .post(format!(
                        "https://graph.facebook.com/{META_GRAPH_VERSION}/{page_id}/videos"
                    ))
                    .bearer_auth(&page_token)
                    .json(&body)
                    .send()
                    .await?;
                let (st, headers, raw, json) =
                    read_response_json_capped(http_resp, MAX_META_JSON_BYTES, "facebook").await?;
                if !st.is_success() {
                    let detail = if json.is_object() {
                        extract_safe_json_error(&json)
                    } else {
                        error_snippet(&raw, 280)
                    };
                    return Err(KanalCastError::PlatformApi {
                        platform: "facebook".into(),
                        message: format!(
                            "FB video publish failed ({st}){}: {detail}",
                            format_retry_after_suffix(&headers)
                        ),
                    });
                }
                (json, native)
            }
        };

        let video_id_raw = resp["id"]
            .as_str()
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "facebook".into(),
                message: format!(
                    "FB video publish failed: {}",
                    extract_safe_json_error(&resp)
                ),
            })?;
        let video_id = validate_numeric_id(video_id_raw, "FB video ID")?.to_string();

        let mut notes = Vec::new();
        self.post_facebook_first_comment(
            &page_token,
            &video_id,
            opts.first_comment.as_deref(),
            native_scheduled,
            &mut notes,
        )
        .await;

        Ok(PublishOutcome {
            platform: Platform::Facebook,
            release_url: format!("https://www.facebook.com/watch/?v={video_id}"),
            remote_post_id: video_id,
            native_scheduled,
            notes,
        })
    }

    pub async fn sync_instagram_analytics(&self, limit: usize) -> Result<Vec<VideoMetricSnapshot>> {
        if self.ig_user_id.trim().is_empty() {
            return Ok(Vec::new());
        }
        let ig_user_id = validate_numeric_id(&self.ig_user_id, "META_IG_USER_ID")?;
        let token = self.access_token().await?;
        let list_http = self
            .http
            .get(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/{ig_user_id}/media"
            ))
            .bearer_auth(&token)
            .query(&[
                ("fields", "id,caption,timestamp,media_type"),
                ("limit", &limit.clamp(1, 25).to_string()),
            ])
            .send()
            .await?;
        let (list_status, list_headers, list_text, list) =
            read_response_json_capped(list_http, MAX_META_JSON_BYTES, "instagram").await?;
        if !list_status.is_success() || list["error"].is_object() {
            return Err(KanalCastError::PlatformApi {
                platform: "instagram".into(),
                message: format!(
                    "Instagram media list failed ({list_status}){}: {}",
                    format_retry_after_suffix(&list_headers),
                    error_snippet(&list_text, 400)
                ),
            });
        }

        let mut out = Vec::new();
        for item in list["data"].as_array().cloned().unwrap_or_default() {
            let id_raw = item["id"].as_str().unwrap_or_default();
            let Ok(id_clean) = validate_numeric_id(id_raw, "Instagram media ID") else {
                continue;
            };
            let id = id_clean.to_string();
            let caption = item["caption"].as_str().unwrap_or("Instagram Post");
            let title: String = caption.lines().next().unwrap_or("Instagram Post").chars().take(80).collect();
            let published_at = item["timestamp"]
                .as_str()
                .and_then(crate::platforms::parse_platform_timestamp)
                .unwrap_or_else(Utc::now);

            let mut insights: serde_json::Value = match self
                .http
                .get(format!(
                    "https://graph.facebook.com/{META_GRAPH_VERSION}/{id}/insights"
                ))
                .bearer_auth(&token)
                .query(&[("metric", "views,reach,saved,likes,comments,shares")])
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => {
                    read_response_json_capped(resp, 1024 * 1024, "instagram")
                        .await
                        .map(|(_, _, _, v)| v)
                        .unwrap_or_default()
                }
                _ => serde_json::Value::Null,
            };

            if insights["error"].is_object()
                || insights["data"]
                    .as_array()
                    .map(|a| a.is_empty())
                    .unwrap_or(true)
            {
                insights = match self
                    .http
                    .get(format!(
                        "https://graph.facebook.com/{META_GRAPH_VERSION}/{id}/insights"
                    ))
                    .bearer_auth(&token)
                    .query(&[("metric", "reach,likes,comments,shares")])
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        read_response_json_capped(resp, 1024 * 1024, "instagram")
                            .await
                            .map(|(_, _, _, v)| v)
                            .unwrap_or_default()
                    }
                    _ => serde_json::Value::Null,
                };
            }

            let (views, reach, saves, likes, comments, shares) =
                parse_instagram_insights_json(&insights);

            out.push(VideoMetricSnapshot {
                id: format!("ig_{}_{}", id, Utc::now().format("%Y%m%d")),
                platform: Platform::Instagram,
                remote_post_id: id,
                title,
                published_at,
                captured_at: Utc::now(),
                views: views.max(reach),
                likes,
                comments,
                shares,
                saves,
                reach,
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

    /// Fetches realtime 24-hour active follower distribution from Instagram Graph API (`online_followers`).
    /// Requires an Instagram Business/Creator account with >= 100 followers; returns empty Vec when unavailable.
    pub async fn fetch_instagram_online_followers(&self) -> Result<Vec<u64>> {
        if self.ig_user_id.trim().is_empty() {
            return Ok(Vec::new());
        }
        let ig_user_id = validate_numeric_id(&self.ig_user_id, "META_IG_USER_ID")?;
        let token = self.access_token().await?;
        let resp = self
            .http
            .get(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/{ig_user_id}/insights"
            ))
            .bearer_auth(&token)
            .query(&[("metric", "online_followers"), ("period", "lifetime")])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Ok(Vec::new());
        }
        let json: serde_json::Value = read_response_json_capped(resp, 1024 * 1024, "instagram")
            .await
            .map(|(_, _, _, v)| v)
            .unwrap_or_default();
        if json["error"].is_object() {
            return Ok(Vec::new());
        }

        let mut sums = [0u64; 24];
        let mut counts = [0u64; 24];

        for metric in json["data"].as_array().cloned().unwrap_or_default() {
            if metric["name"].as_str() != Some("online_followers") {
                continue;
            }
            for entry in metric["values"].as_array().cloned().unwrap_or_default() {
                if let Some(obj) = entry["value"].as_object() {
                    for (hr_str, val) in obj {
                        if let Ok(hr) = hr_str.parse::<usize>() {
                            if hr < 24 {
                                sums[hr] += val.as_u64().unwrap_or(0);
                                counts[hr] += 1;
                            }
                        }
                    }
                }
            }
        }

        if counts.iter().all(|&c| c == 0) {
            return Ok(Vec::new());
        }
        Ok((0..24)
            .map(|h| sums[h].checked_div(counts[h]).unwrap_or(0))
            .collect())
    }

    pub async fn sync_facebook_analytics(&self, limit: usize) -> Result<Vec<VideoMetricSnapshot>> {
        if self.page_id.trim().is_empty() {
            return Ok(Vec::new());
        }
        let page_id = validate_numeric_id(&self.page_id, "META_PAGE_ID")?;
        let user_token = self.access_token().await?;
        let page_token = self.resolve_page_token(&user_token).await?;

        let list_http = self
            .http
            .get(format!(
                "https://graph.facebook.com/{META_GRAPH_VERSION}/{page_id}/videos"
            ))
            .bearer_auth(&page_token)
            .query(&[
                ("fields", "id,title,description,created_time,length"),
                ("limit", &limit.clamp(1, 25).to_string()),
            ])
            .send()
            .await?;
        let (list_status, list_headers, list_text, list) =
            read_response_json_capped(list_http, MAX_META_JSON_BYTES, "facebook").await?;
        if !list_status.is_success() || list["error"].is_object() {
            return Err(KanalCastError::PlatformApi {
                platform: "facebook".into(),
                message: format!(
                    "Facebook video list failed ({list_status}){}: {}",
                    format_retry_after_suffix(&list_headers),
                    error_snippet(&list_text, 400)
                ),
            });
        }

        let mut out = Vec::new();
        for item in list["data"].as_array().cloned().unwrap_or_default() {
            let id_raw = item["id"].as_str().unwrap_or_default();
            let Ok(id_clean) = validate_numeric_id(id_raw, "Facebook video ID") else {
                continue;
            };
            let id = id_clean.to_string();
            let title = item["title"]
                .as_str()
                .or_else(|| item["description"].as_str())
                .unwrap_or("Facebook Video")
                .lines()
                .next()
                .unwrap_or("Facebook Video")
                .chars()
                .take(80)
                .collect();
            let published_at = item["created_time"]
                .as_str()
                .and_then(crate::platforms::parse_platform_timestamp)
                .unwrap_or_else(Utc::now);
            let duration_sec = item["length"].as_f64().unwrap_or(0.0);

            // Query standard Page Video metrics separately from Reels-only metrics so Graph API
            // does not reject the entire request with (#100) invalid insights metric.
            let mut insights: serde_json::Value = match self
                .http
                .get(format!(
                    "https://graph.facebook.com/{META_GRAPH_VERSION}/{id}/video_insights"
                ))
                .bearer_auth(&page_token)
                .query(&[(
                    "metric",
                    "total_video_views,total_video_reactions_by_type_total,post_video_social_actions",
                )])
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => {
                    read_response_json_capped(resp, 1024 * 1024, "facebook")
                        .await
                        .map(|(_, _, _, v)| v)
                        .unwrap_or_default()
                }
                _ => serde_json::Value::Null,
            };

            if insights["error"].is_object()
                || insights["data"]
                    .as_array()
                    .map(|a| a.is_empty())
                    .unwrap_or(true)
            {
                insights = match self
                    .http
                    .get(format!(
                        "https://graph.facebook.com/{META_GRAPH_VERSION}/{id}/video_insights"
                    ))
                    .bearer_auth(&page_token)
                    .query(&[(
                        "metric",
                        "fb_reels_total_plays,post_video_likes_by_reaction_type,post_video_social_actions",
                    )])
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        read_response_json_capped(resp, 1024 * 1024, "facebook")
                            .await
                            .map(|(_, _, _, v)| v)
                            .unwrap_or_default()
                    }
                    _ => serde_json::Value::Null,
                };
            }

            let (views, likes, comments, shares) = parse_facebook_insights_json(&insights);

            out.push(VideoMetricSnapshot {
                id: format!("fb_{}_{}", id, Utc::now().format("%Y%m%d")),
                platform: Platform::Facebook,
                remote_post_id: id,
                title,
                published_at,
                captured_at: Utc::now(),
                views,
                likes,
                comments,
                shares,
                saves: 0,
                reach: views,
                watch_time_minutes: 0.0,
                avg_view_duration_sec: 0.0,
                avg_view_percentage: 0.0,
                duration_sec,
                subs_gained: 0,
                traffic_sources: HashMap::new(),
                retention_curve: Vec::new(),
            });
        }
        Ok(out)
    }
}

fn parse_meta_discovery_json(resp: &serde_json::Value) -> MetaDiscoveryResult {
    if resp["error"].is_object() {
        return MetaDiscoveryResult {
            diagnostic: Some(format!(
                "Meta Graph API /me/accounts error: {}",
                extract_safe_json_error(resp)
            )),
            ..Default::default()
        };
    }

    let Some(arr) = resp["data"].as_array() else {
        return MetaDiscoveryResult {
            diagnostic: Some(
                "Meta /me/accounts returned no page list. Check Facebook Login permissions.".into(),
            ),
            ..Default::default()
        };
    };

    let mut out = MetaDiscoveryResult {
        pages_found: arr.len(),
        ..Default::default()
    };

    for item in arr {
        let pid = item["id"].as_str().map(String::from);
        let pname = item["name"].as_str().map(String::from);
        let ig_obj = if item["instagram_business_account"]["id"].is_string() {
            &item["instagram_business_account"]
        } else {
            &item["connected_instagram_account"]
        };
        let iid = ig_obj["id"].as_str().map(String::from);
        let iuser = ig_obj["username"].as_str().map(String::from);

        if out.page_id.is_none() {
            out.page_id = pid.clone();
            out.page_name = pname.clone();
        }
        if iid.is_some() {
            out.page_id = pid.or(out.page_id);
            out.page_name = pname.or(out.page_name);
            out.ig_user_id = iid;
            out.ig_username = iuser;
            break;
        }
    }

    if out.pages_found == 0 {
        out.diagnostic = Some(
            "Meta returned 0 Facebook Pages for this token. Ensure: (1) you have a Facebook Page, (2) you selected/checked that Page in the Facebook Login consent screen, and (3) your Instagram account is switched to Professional (Creator/Business) and linked to that Page."
                .into(),
        );
    } else if out.ig_user_id.is_none() {
        out.diagnostic = Some(format!(
            "Found Facebook Page '{}' (ID {}), but no linked Instagram Business/Creator account was returned. Link your Professional Instagram account to this Facebook Page in Meta Accounts Center, then re-detect.",
            out.page_name.as_deref().unwrap_or("Page"),
            out.page_id.as_deref().unwrap_or("")
        ));
    }

    out
}

fn parse_instagram_insights_json(insights: &serde_json::Value) -> (u64, u64, u64, u64, u64, u64) {
    let mut views = 0u64;
    let mut reach = 0u64;
    let mut saves = 0u64;
    let mut likes = 0u64;
    let mut comments = 0u64;
    let mut shares = 0u64;
    for m in insights["data"].as_array().cloned().unwrap_or_default() {
        let val = m["values"][0]["value"].as_u64().unwrap_or(0);
        match m["name"].as_str().unwrap_or("") {
            "views" => views = val,
            "reach" => reach = val,
            "saved" => saves = val,
            "likes" => likes = val,
            "comments" => comments = val,
            "shares" => shares = val,
            _ => {}
        }
    }
    (views, reach, saves, likes, comments, shares)
}

fn parse_facebook_insights_json(insights: &serde_json::Value) -> (u64, u64, u64, u64) {
    let mut views = 0u64;
    let mut likes = 0u64;
    let mut comments = 0u64;
    let mut shares = 0u64;
    for m in insights["data"].as_array().cloned().unwrap_or_default() {
        let v = &m["values"][0]["value"];
        match m["name"].as_str().unwrap_or("") {
            "total_video_views" | "fb_reels_total_plays" => {
                views = views.max(v.as_u64().unwrap_or(0));
            }
            "total_video_reactions_by_type_total" | "post_video_likes_by_reaction_type" => {
                if let Some(obj) = v.as_object() {
                    likes = obj.values().filter_map(|x| x.as_u64()).sum();
                }
            }
            "post_video_social_actions" => {
                if let Some(obj) = v.as_object() {
                    for (k, val) in obj {
                        let count = val.as_u64().unwrap_or(0);
                        let kl = k.to_ascii_lowercase();
                        if kl.contains("comment") {
                            comments += count;
                        } else if kl.contains("share") {
                            shares += count;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    (views, likes, comments, shares)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_discovery_prefers_page_with_linked_instagram_account() {
        let payload = serde_json::json!({
            "data": [
                { "id": "111", "name": "Unlinked Page" },
                {
                    "id": "222",
                    "name": "Creator Page",
                    "connected_instagram_account": { "id": "999", "username": "creator_ig" }
                }
            ]
        });
        let res = parse_meta_discovery_json(&payload);
        assert_eq!(res.pages_found, 2);
        assert_eq!(res.page_id.as_deref(), Some("222"));
        assert_eq!(res.ig_user_id.as_deref(), Some("999"));
        assert_eq!(res.ig_username.as_deref(), Some("creator_ig"));
        assert!(res.diagnostic.is_none());
    }

    #[test]
    fn meta_discovery_reports_graph_errors_and_missing_ig() {
        let err_payload = serde_json::json!({
            "error": { "code": 190, "message": "Invalid OAuth access token." }
        });
        let err_res = parse_meta_discovery_json(&err_payload);
        assert!(err_res.diagnostic.unwrap_or_default().contains("190"));

        let no_ig = serde_json::json!({
            "data": [{ "id": "333", "name": "Solo Page" }]
        });
        let no_ig_res = parse_meta_discovery_json(&no_ig);
        assert_eq!(no_ig_res.page_id.as_deref(), Some("333"));
        assert!(no_ig_res.ig_user_id.is_none());
        assert!(no_ig_res.diagnostic.is_some());
    }

    #[test]
    fn meta_insights_parsers_handle_ig_and_fb_reels_metrics() {
        let ig_json = serde_json::json!({
            "data": [
                { "name": "views", "values": [{ "value": 1200 }] },
                { "name": "reach", "values": [{ "value": 980 }] },
                { "name": "saved", "values": [{ "value": 45 }] },
                { "name": "likes", "values": [{ "value": 110 }] },
                { "name": "comments", "values": [{ "value": 12 }] },
                { "name": "shares", "values": [{ "value": 24 }] }
            ]
        });
        assert_eq!(
            parse_instagram_insights_json(&ig_json),
            (1200, 980, 45, 110, 12, 24)
        );

        let fb_json = serde_json::json!({
            "data": [
                { "name": "fb_reels_total_plays", "values": [{ "value": 5400 }] },
                { "name": "post_video_likes_by_reaction_type", "values": [{ "value": { "LIKE": 80, "LOVE": 20 } }] },
                { "name": "post_video_social_actions", "values": [{ "value": { "COMMENT": 9, "SHARE": 15 } }] }
            ]
        });
        assert_eq!(parse_facebook_insights_json(&fb_json), (5400, 100, 9, 15));
    }
}
