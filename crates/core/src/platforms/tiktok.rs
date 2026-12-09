use crate::config::{SecretKey, SecretStore};
use crate::error::{KanalCastError, Result};
use crate::http::{
    api_client, error_snippet, extract_safe_json_error, format_retry_after_suffix,
    parse_retry_after_secs, read_response_json_capped, read_response_text_capped, upload_client,
    validate_https_url_hosts,
};
use crate::models::{Platform, PublishOutcome, TiktokOptions, VideoMetricSnapshot};
use chrono::{TimeZone, Utc};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

const MAX_SINGLE_CHUNK: usize = 64 * 1024 * 1024; // 64 MiB
const CHUNK_SIZE: usize = 10 * 1024 * 1024; // 10 MiB (must be 5..=64 MiB)
const MAX_TIKTOK_JSON_BYTES: usize = 4 * 1024 * 1024; // 4 MiB
const TIKTOK_SCOPES: &str = "user.info.basic,user.info.stats,video.list,video.upload,video.publish";

static TIKTOK_TOKEN_EPOCH: AtomicU64 = AtomicU64::new(0);

/// Invalidates the in-memory TikTok OAuth access token cache immediately (e.g. on account switch or disconnect).
pub fn invalidate_token_cache() {
    TIKTOK_TOKEN_EPOCH.fetch_add(1, Ordering::Release);
}

fn token_fingerprint(client_key: &str, refresh_token: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(client_key.as_bytes());
    hasher.update([0u8]);
    hasher.update(refresh_token.as_bytes());
    hasher.finalize().into()
}

fn public_post_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#""publicaly_available_post_id"\s*:\s*\[\s*"?(\d+)"#)
            .expect("valid static tiktok post_id regex")
    })
}

#[derive(Debug, Clone)]
pub struct TiktokTokenMeta {
    pub access_token: String,
    pub refresh_token: String,
    pub open_id: String,
    pub refresh_expires_in: Option<u64>,
}

pub struct TiktokClient {
    http: reqwest::Client,
    upload_http: reqwest::Client,
    client_key: String,
    client_secret: String,
}

impl TiktokClient {
    pub fn from_env_or_store() -> Result<Self> {
        let client_key =
            SecretStore::get(SecretKey::TiktokClientKey).ok_or_else(|| KanalCastError::Auth {
                platform: "tiktok".into(),
                message: "Missing TIKTOK_CLIENT_KEY secret.".into(),
            })?;
        let client_secret = SecretStore::get(SecretKey::TiktokClientSecret).ok_or_else(|| {
            KanalCastError::Auth {
                platform: "tiktok".into(),
                message: "Missing TIKTOK_CLIENT_SECRET secret.".into(),
            }
        })?;
        Ok(Self {
            http: api_client(),
            upload_http: upload_client(),
            client_key,
            client_secret,
        })
    }

    pub async fn from_env_or_store_async() -> Result<Self> {
        let client_key = SecretStore::get_async(SecretKey::TiktokClientKey)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "tiktok".into(),
                message: "Missing TIKTOK_CLIENT_KEY secret.".into(),
            })?;
        let client_secret = SecretStore::get_async(SecretKey::TiktokClientSecret)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "tiktok".into(),
                message: "Missing TIKTOK_CLIENT_SECRET secret.".into(),
            })?;
        Ok(Self {
            http: api_client(),
            upload_http: upload_client(),
            client_key,
            client_secret,
        })
    }

    /// TikTok strictly requires an HTTPS redirect URI registered in TikTok for Developers.
    pub fn build_auth_url(&self, https_redirect_uri: &str, state: &str, challenge: &str) -> String {
        let mut url = url::Url::parse("https://www.tiktok.com/v2/auth/authorize/")
            .expect("valid static TikTok authorize URL");
        url.query_pairs_mut()
            .append_pair("client_key", &self.client_key)
            .append_pair("scope", TIKTOK_SCOPES)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", https_redirect_uri)
            .append_pair("state", state)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        url.to_string()
    }

    pub async fn exchange_code_with_meta(
        &self,
        code: &str,
        https_redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<TiktokTokenMeta> {
        let http_resp = self
            .http
            .post("https://open.tiktokapis.com/v2/oauth/token/")
            .form(&[
                ("client_key", self.client_key.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("code", code),
                ("grant_type", "authorization_code"),
                ("redirect_uri", https_redirect_uri),
                ("code_verifier", code_verifier),
            ])
            .send()
            .await?;
        let (status, headers, body_text, resp) =
            read_response_json_capped(http_resp, 2 * 1024 * 1024, "tiktok").await?;
        if !status.is_success() {
            let detail = if resp.is_object() {
                extract_safe_json_error(&resp)
            } else {
                error_snippet(&body_text, 240)
            };
            return Err(KanalCastError::Auth {
                platform: "tiktok".into(),
                message: format!(
                    "TikTok token exchange failed ({status}){}: {detail}",
                    format_retry_after_suffix(&headers)
                ),
            });
        }

        let access_token = resp["access_token"]
            .as_str()
            .ok_or_else(|| KanalCastError::Auth {
                platform: "tiktok".into(),
                message: format!(
                    "TikTok token exchange failed: {}",
                    extract_safe_json_error(&resp)
                ),
            })?
            .to_string();
        let refresh_token = resp["refresh_token"].as_str().unwrap_or_default().to_string();
        let open_id = resp["open_id"].as_str().unwrap_or_default().to_string();
        let refresh_expires_in = resp["refresh_expires_in"]
            .as_u64()
            .or(Some(365 * 86_400));
        Ok(TiktokTokenMeta {
            access_token,
            refresh_token,
            open_id,
            refresh_expires_in,
        })
    }

    pub async fn refresh_access_token(&self) -> Result<String> {
        #[derive(Clone)]
        struct CachedTiktokToken {
            token: String,
            fingerprint: [u8; 32],
            epoch: u64,
            expires_at: std::time::Instant,
        }
        static SINGLE_FLIGHT: std::sync::OnceLock<tokio::sync::Mutex<Option<CachedTiktokToken>>> =
            std::sync::OnceLock::new();
        let lock = SINGLE_FLIGHT.get_or_init(|| tokio::sync::Mutex::new(None));
        let mut cache_guard = lock.lock().await;

        let refresh = SecretStore::get_async(SecretKey::TiktokRefreshToken)
            .await
            .ok_or_else(|| {
                *cache_guard = None;
                KanalCastError::Auth {
                    platform: "tiktok".into(),
                    message: "Missing TIKTOK_REFRESH_TOKEN. Run `kanalcast auth tiktok` first."
                        .into(),
                }
            })?;
        let current_fp = token_fingerprint(&self.client_key, &refresh);
        let current_epoch = TIKTOK_TOKEN_EPOCH.load(Ordering::Acquire);
        if let Some(ref cached) = *cache_guard {
            if cached.epoch == current_epoch
                && cached.fingerprint == current_fp
                && std::time::Instant::now() < cached.expires_at
            {
                return Ok(cached.token.clone());
            }
        }

        let http_resp = self
            .http
            .post("https://open.tiktokapis.com/v2/oauth/token/")
            .form(&[
                ("client_key", self.client_key.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh.as_str()),
            ])
            .send()
            .await?;
        let (status, headers, body_text, resp) =
            read_response_json_capped(http_resp, 2 * 1024 * 1024, "tiktok").await?;
        if !status.is_success() {
            return Err(KanalCastError::Auth {
                platform: "tiktok".into(),
                message: format!(
                    "TikTok refresh failed ({status}){}: {}",
                    format_retry_after_suffix(&headers),
                    if resp.is_object() {
                        extract_safe_json_error(&resp)
                    } else {
                        error_snippet(&body_text, 240)
                    }
                ),
            });
        }

        // Persist rotated refresh_token and updated refresh expiry/open_id under the single-flight
        // lock so concurrent tasks never lose a rotated token or hit false expiry blocks.
        let mut effective_refresh = refresh.clone();
        let mut rotated_token = false;
        if let Some(rotated) = resp["refresh_token"].as_str() {
            if !rotated.is_empty() && rotated != refresh {
                effective_refresh = rotated.to_string();
                rotated_token = true;
                if SecretStore::prefer_env_overrides() {
                    tracing::warn!(
                        "TikTok rotated its refresh_token while running in CI/env-override mode; update the TIKTOK_REFRESH_TOKEN secret if subsequent runs fail."
                    );
                } else {
                    SecretStore::set_async(SecretKey::TiktokRefreshToken, rotated.to_string())
                        .await?;
                }
            }
        }
        if !SecretStore::prefer_env_overrides() {
            let new_refresh_expires_at = resp["refresh_expires_in"].as_u64().map(|secs| {
                (Utc::now() + chrono::Duration::seconds(secs as i64)).to_rfc3339()
            });
            let returned_open_id = resp["open_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if rotated_token || new_refresh_expires_at.is_some() || returned_open_id.is_some() {
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = crate::config::AppConfig::update(|c| {
                        if let Some(exp) = new_refresh_expires_at {
                            c.tiktok_token_expires_at = Some(exp);
                        }
                        if c.tiktok_open_id.trim().is_empty() {
                            if let Some(oid) = returned_open_id {
                                c.tiktok_open_id = oid;
                            }
                        }
                    });
                })
                .await;
            }
        }

        let access = resp["access_token"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| KanalCastError::Auth {
                platform: "tiktok".into(),
                message: format!("TikTok refresh failed: {}", extract_safe_json_error(&resp)),
            })?;
        let ttl_secs = resp["expires_in"]
            .as_u64()
            .unwrap_or(3600)
            .saturating_sub(120)
            .clamp(60, 82_800);
        let stored_epoch = TIKTOK_TOKEN_EPOCH.load(Ordering::Acquire);
        *cache_guard = Some(CachedTiktokToken {
            token: access.clone(),
            fingerprint: token_fingerprint(&self.client_key, &effective_refresh),
            epoch: stored_epoch,
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(ttl_secs),
        });
        Ok(access)
    }

    async fn init_upload_session(
        &self,
        access_token: &str,
        video_size: usize,
        opts: &TiktokOptions,
    ) -> Result<(String, String, usize, usize)> {
        if video_size == 0 {
            return Err(KanalCastError::Validation("Video file is empty.".into()));
        }
        let (chunk_size, total_chunk_count) = chunk_plan(video_size);
        let is_inbox = opts.post_mode.eq_ignore_ascii_case("UPLOAD");

        let endpoint = if is_inbox {
            "https://open.tiktokapis.com/v2/post/publish/inbox/video/init/"
        } else {
            "https://open.tiktokapis.com/v2/post/publish/video/init/"
        };

        let body = if is_inbox {
            serde_json::json!({
                "source_info": {
                    "source": "FILE_UPLOAD",
                    "video_size": video_size,
                    "chunk_size": chunk_size,
                    "total_chunk_count": total_chunk_count
                }
            })
        } else {
            let mut post_info = serde_json::json!({
                "title": opts.caption.chars().take(2000).collect::<String>(),
                "privacy_level": opts.privacy_level,
                "disable_duet": opts.disable_duet,
                "disable_comment": opts.disable_comment,
                "disable_stitch": opts.disable_stitch,
                "is_aigc": opts.is_aigc,
            });
            if let Some(ts) = opts.cover_timestamp_ms {
                post_info["video_cover_timestamp_ms"] = serde_json::json!(ts);
            }
            serde_json::json!({
                "post_info": post_info,
                "source_info": {
                    "source": "FILE_UPLOAD",
                    "video_size": video_size,
                    "chunk_size": chunk_size,
                    "total_chunk_count": total_chunk_count
                }
            })
        };

        let init_http = self
            .http
            .post(endpoint)
            .bearer_auth(access_token)
            .header("Content-Type", "application/json; charset=UTF-8")
            .json(&body)
            .send()
            .await?;
        let (init_status, init_headers, init_raw, init) =
            read_response_json_capped(init_http, MAX_TIKTOK_JSON_BYTES, "tiktok").await?;
        if !init_status.is_success() {
            let detail = if init.is_object() {
                extract_safe_json_error(&init)
            } else {
                error_snippet(&init_raw, 300)
            };
            return Err(KanalCastError::PlatformApi {
                platform: "tiktok".into(),
                message: format!(
                    "TikTok init failed ({init_status}){}: {detail}",
                    format_retry_after_suffix(&init_headers)
                ),
            });
        }

        let publish_id = init["data"]["publish_id"]
            .as_str()
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "tiktok".into(),
                message: format!("TikTok init failed: {}", extract_safe_json_error(&init)),
            })?
            .to_string();
        let upload_url_raw = init["data"]["upload_url"]
            .as_str()
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "tiktok".into(),
                message: format!(
                    "TikTok init returned no upload_url: {}",
                    extract_safe_json_error(&init)
                ),
            })?;
        let upload_url = validate_https_url_hosts(
            upload_url_raw,
            &["tiktokapis.com", "tiktokv.com", "tiktokcdn.com", "tiktok.com"],
            "TikTok upload URL",
        )?
        .to_string();

        Ok((publish_id, upload_url, chunk_size, total_chunk_count))
    }

    async fn poll_publish_outcome(
        &self,
        access_token: &str,
        publish_id: &str,
    ) -> Result<PublishOutcome> {
        let mut notes = Vec::new();
        let mut release_url = "https://www.tiktok.com/".to_string();
        let mut post_id = publish_id.to_string();
        let mut completed = false;

        for _ in 0..24 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let st_http = self
                .http
                .post("https://open.tiktokapis.com/v2/post/publish/status/fetch/")
                .bearer_auth(access_token)
                .header("Content-Type", "application/json; charset=UTF-8")
                .json(&serde_json::json!({ "publish_id": publish_id }))
                .send()
                .await?;
            let (http_status, st_headers, raw, parsed) =
                read_response_json_capped(st_http, MAX_TIKTOK_JSON_BYTES, "tiktok").await?;
            let api_err_code = parsed["error"]["code"].as_str().unwrap_or("ok");
            if !http_status.is_success() || (!api_err_code.is_empty() && api_err_code != "ok") {
                return Err(KanalCastError::PlatformApi {
                    platform: "tiktok".into(),
                    message: format!(
                        "TikTok publish status check failed ({http_status}){}: {}",
                        format_retry_after_suffix(&st_headers),
                        error_snippet(&raw, 300)
                    ),
                });
            }
            let status = parsed["data"]["status"].as_str().unwrap_or("PROCESSING_UPLOAD");

            if status == "SEND_TO_USER_INBOX" {
                release_url = "https://www.tiktok.com/".to_string();
                notes.push(
                    "Sent to TikTok Inbox Draft (UPLOAD mode). Open the TikTok mobile app within 24h to tap Publish."
                        .into(),
                );
                completed = true;
                break;
            }
            if status == "PUBLISH_COMPLETE" {
                if let Some(pid) = extract_public_post_id_safe(&raw) {
                    post_id = pid.clone();
                    release_url = format!("https://www.tiktok.com/video/{pid}");
                }
                completed = true;
                break;
            }
            if status == "FAILED" {
                return Err(KanalCastError::PlatformApi {
                    platform: "tiktok".into(),
                    message: format!("TikTok publish failed: {}", error_snippet(&raw, 300)),
                });
            }
        }

        if !completed {
            return Err(KanalCastError::PlatformApi {
                platform: "tiktok".into(),
                message: format!(
                    "Timed out waiting for TikTok publish '{publish_id}' to finish processing."
                ),
            });
        }

        Ok(PublishOutcome {
            platform: Platform::Tiktok,
            remote_post_id: post_id,
            release_url,
            native_scheduled: false,
            notes,
        })
    }

    async fn upload_chunk_with_retry(
        &self,
        upload_url: &str,
        chunk_idx: usize,
        start: usize,
        end: usize,
        total_size: usize,
        chunk: Vec<u8>,
    ) -> Result<()> {
        let content_range = format!("bytes {start}-{end}/{total_size}");
        let content_len = chunk.len().to_string();
        let req_template = self
            .upload_http
            .put(upload_url)
            .header("Content-Type", "video/mp4")
            .header("Content-Length", &content_len)
            .header("Content-Range", &content_range)
            .body(chunk);
        let mut attempt = 0u8;
        let put = loop {
            attempt += 1;
            let req = req_template.try_clone().ok_or_else(|| {
                KanalCastError::Media("Failed to clone TikTok upload chunk request.".into())
            })?;
            let res = req.send().await;
            match res {
                Ok(r) if (r.status().is_server_error() || r.status().as_u16() == 429) && attempt < 3 => {
                    let wait_secs = parse_retry_after_secs(r.headers(), 60)
                        .unwrap_or_else(|| u64::from(attempt) * 2);
                    tokio::time::sleep(Duration::from_secs(wait_secs)).await;
                    continue;
                }
                Ok(r) => break r,
                Err(_) if attempt < 3 => {
                    tokio::time::sleep(Duration::from_secs(u64::from(attempt) * 2)).await;
                    continue;
                }
                Err(e) => return Err(e.into()),
            }
        };
        if !put.status().is_success() && put.status().as_u16() != 206 {
            let st = put.status();
            let retry_suffix = format_retry_after_suffix(put.headers());
            let txt = read_response_text_capped(put, 512 * 1024, "tiktok")
                .await
                .unwrap_or_default();
            return Err(KanalCastError::PlatformApi {
                platform: "tiktok".into(),
                message: format!(
                    "TikTok chunk {chunk_idx} upload failed ({st}){retry_suffix}: {}",
                    error_snippet(&txt, 300)
                ),
            });
        }
        Ok(())
    }

    /// Uploads video bytes to TikTok via chunked `FILE_UPLOAD` (<=64 MiB single chunk, else 10 MiB).
    /// Supports both `UPLOAD` (Inbox Draft for pre-audit apps) and `DIRECT_POST` (audited apps).
    pub async fn upload_video_bytes(
        &self,
        video_bytes: &[u8],
        opts: &TiktokOptions,
    ) -> Result<PublishOutcome> {
        let access_token = self.refresh_access_token().await?;
        let video_size = video_bytes.len();
        let (publish_id, upload_url, chunk_size, total_chunk_count) =
            self.init_upload_session(&access_token, video_size, opts).await?;

        for i in 0..total_chunk_count {
            let start = i * chunk_size;
            let end = if i + 1 == total_chunk_count {
                video_size - 1
            } else {
                start + chunk_size - 1
            };
            let slice = video_bytes[start..=end].to_vec();
            self.upload_chunk_with_retry(&upload_url, i, start, end, video_size, slice)
                .await?;
        }

        self.poll_publish_outcome(&access_token, &publish_id).await
    }

    /// Streams local video files directly from disk in chunks instead of loading entire videos into RAM.
    pub async fn upload_video_file(
        &self,
        video_path: &Path,
        opts: &TiktokOptions,
    ) -> Result<PublishOutcome> {
        let access_token = self.refresh_access_token().await?;
        let file_size = tokio::fs::metadata(video_path).await?.len() as usize;
        let (publish_id, upload_url, chunk_size, total_chunk_count) =
            self.init_upload_session(&access_token, file_size, opts).await?;

        let mut file = tokio::fs::File::open(video_path).await?;
        for i in 0..total_chunk_count {
            let start = i * chunk_size;
            let end = if i + 1 == total_chunk_count {
                file_size - 1
            } else {
                start + chunk_size - 1
            };
            let len = end - start + 1;
            let mut buf = vec![0u8; len];
            file.seek(std::io::SeekFrom::Start(start as u64)).await?;
            file.read_exact(&mut buf).await?;

            self.upload_chunk_with_retry(&upload_url, i, start, end, file_size, buf)
                .await?;
        }

        self.poll_publish_outcome(&access_token, &publish_id).await
    }

    pub async fn sync_analytics(&self, max_count: usize) -> Result<Vec<VideoMetricSnapshot>> {
        let token = self.refresh_access_token().await?;
        let http_resp = self
            .http
            .post("https://open.tiktokapis.com/v2/video/list/?fields=id,title,create_time,duration,view_count,like_count,comment_count,share_count")
            .bearer_auth(&token)
            .json(&serde_json::json!({ "max_count": max_count.clamp(1, 20) }))
            .send()
            .await?;
        let (status, headers, text, resp) =
            read_response_json_capped(http_resp, MAX_TIKTOK_JSON_BYTES, "tiktok").await?;
        let err_code = resp["error"]["code"].as_str().unwrap_or("ok");
        if !status.is_success() || (err_code != "ok" && !err_code.is_empty()) {
            return Err(KanalCastError::PlatformApi {
                platform: "tiktok".into(),
                message: format!(
                    "TikTok video list failed ({status}){}: {}",
                    format_retry_after_suffix(&headers),
                    error_snippet(&text, 400)
                ),
            });
        }

        let mut out = Vec::new();
        for v in resp["data"]["videos"].as_array().cloned().unwrap_or_default() {
            let id = v["id"].as_str().unwrap_or_default().to_string();
            if id.is_empty() {
                continue;
            }
            let title = v["title"].as_str().unwrap_or("TikTok Video").to_string();
            let ts = v["create_time"].as_i64().unwrap_or(0);
            let published_at = if ts > 0 {
                Utc.timestamp_opt(ts, 0).single().unwrap_or_else(Utc::now)
            } else {
                Utc::now()
            };

            out.push(VideoMetricSnapshot {
                id: format!("tt_{}_{}", id, Utc::now().format("%Y%m%d")),
                platform: Platform::Tiktok,
                remote_post_id: id,
                title,
                published_at,
                captured_at: Utc::now(),
                views: v["view_count"].as_u64().unwrap_or(0),
                likes: v["like_count"].as_u64().unwrap_or(0),
                comments: v["comment_count"].as_u64().unwrap_or(0),
                shares: v["share_count"].as_u64().unwrap_or(0),
                saves: 0,
                reach: v["view_count"].as_u64().unwrap_or(0),
                watch_time_minutes: 0.0,
                avg_view_duration_sec: 0.0,
                avg_view_percentage: 0.0,
                duration_sec: v["duration"].as_f64().unwrap_or(0.0),
                subs_gained: 0,
                traffic_sources: HashMap::new(),
                retention_curve: Vec::new(),
            });
        }
        Ok(out)
    }
}

pub fn chunk_plan(video_size: usize) -> (usize, usize) {
    if video_size <= MAX_SINGLE_CHUNK {
        (video_size, 1)
    } else {
        (CHUNK_SIZE, video_size / CHUNK_SIZE)
    }
}

/// Extracts TikTok's int64 `publicaly_available_post_id` directly from raw JSON so it is never
/// rounded by IEEE-754 f64 parsers past 2^53.
pub fn extract_public_post_id_safe(raw: &str) -> Option<String> {
    public_post_id_re().captures(raw).map(|c| c[1].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_plan_matches_tiktok_limits() {
        assert_eq!(chunk_plan(25 * 1024 * 1024), (25 * 1024 * 1024, 1));
        assert_eq!(chunk_plan(75 * 1024 * 1024), (10 * 1024 * 1024, 7));
    }

    #[test]
    fn int64_post_id_extraction_does_not_round() {
        let raw = r#"{"data":{"status":"PUBLISH_COMPLETE","publicaly_available_post_id":[7412345678901234567]}}"#;
        assert_eq!(
            extract_public_post_id_safe(raw).as_deref(),
            Some("7412345678901234567")
        );
    }
}
