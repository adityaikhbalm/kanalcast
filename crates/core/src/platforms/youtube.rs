use crate::config::{AppConfig, SecretKey, SecretStore};
use crate::error::{KanalCastError, Result};
use crate::http::{
    api_client, error_snippet, extract_safe_json_error, sanitize_error_text, upload_client,
    validate_https_url_hosts,
};
use crate::models::{
    Platform, PublishOutcome, RetentionPoint, TrendingVideo, VideoMetricSnapshot, YoutubeOptions,
};
use chrono::{DateTime, Utc};
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use uuid::Uuid;

fn iso8601_duration_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"PT(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?").unwrap())
}

const CHUNK_SIZE: usize = 8 * 1024 * 1024; // 8 MiB (YouTube requires multiples of 256 KiB)
const SCOPES: &str = "https://www.googleapis.com/auth/youtube.upload \
                      https://www.googleapis.com/auth/youtube \
                      https://www.googleapis.com/auth/youtube.force-ssl \
                      https://www.googleapis.com/auth/yt-analytics.readonly";

#[derive(Debug, Clone)]
pub struct YoutubeTokenMeta {
    pub access_token: String,
    pub refresh_token: String,
    /// Present (~604799s = 7 days) only when the Google OAuth app is in Testing mode; None in Production.
    pub refresh_expires_in: Option<u64>,
}

pub struct YoutubeClient {
    http: reqwest::Client,
    upload_http: reqwest::Client,
    client_id: String,
    client_secret: String,
    audit_locked_private: bool,
}

impl YoutubeClient {
    pub fn from_config(cfg: &AppConfig) -> Result<Self> {
        let client_id =
            SecretStore::get(SecretKey::YoutubeClientId).ok_or_else(|| KanalCastError::Auth {
                platform: "youtube".into(),
                message: "Missing YOUTUBE_CLIENT_ID secret.".into(),
            })?;
        let client_secret = SecretStore::get(SecretKey::YoutubeClientSecret).ok_or_else(|| {
            KanalCastError::Auth {
                platform: "youtube".into(),
                message: "Missing YOUTUBE_CLIENT_SECRET secret.".into(),
            }
        })?;
        Ok(Self {
            http: api_client(),
            upload_http: upload_client(),
            client_id,
            client_secret,
            audit_locked_private: cfg.youtube_audit_locked_private,
        })
    }

    pub fn build_auth_url(&self, redirect_uri: &str, state: &str, challenge: &str) -> String {
        let mut url = url::Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
        url.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", SCOPES)
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent")
            .append_pair("state", state)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        url.to_string()
    }

    pub async fn exchange_code_with_meta(
        &self,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<YoutubeTokenMeta> {
        let resp = self
            .http
            .post("https://oauth2.googleapis.com/token")
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("code", code),
                ("code_verifier", code_verifier),
                ("redirect_uri", redirect_uri),
                ("grant_type", "authorization_code"),
            ])
            .send()
            .await?;

        let status = resp.status();
        let text = resp.text().await?;
        let body: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        if !status.is_success() {
            let detail = if body.is_object() {
                extract_safe_json_error(&body)
            } else {
                error_snippet(&text, 300)
            };
            return Err(KanalCastError::Auth {
                platform: "youtube".into(),
                message: format!("Token exchange failed ({status}): {detail}"),
            });
        }

        let access_token = body["access_token"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let refresh_token = body["refresh_token"]
            .as_str()
            .ok_or_else(|| KanalCastError::Auth {
                platform: "youtube".into(),
                message: "Google did not return a refresh_token. Revoke prior consent and retry."
                    .into(),
            })?
            .to_string();
        let refresh_expires_in = body["refresh_token_expires_in"].as_u64();
        Ok(YoutubeTokenMeta {
            access_token,
            refresh_token,
            refresh_expires_in,
        })
    }

    pub async fn refresh_access_token(&self) -> Result<String> {
        #[derive(Clone)]
        struct CachedYoutubeToken {
            token: String,
            expires_at: std::time::Instant,
        }
        static SINGLE_FLIGHT: std::sync::OnceLock<tokio::sync::Mutex<Option<CachedYoutubeToken>>> =
            std::sync::OnceLock::new();
        let lock = SINGLE_FLIGHT.get_or_init(|| tokio::sync::Mutex::new(None));
        let mut cache_guard = lock.lock().await;
        if let Some(ref cached) = *cache_guard {
            if std::time::Instant::now() < cached.expires_at {
                return Ok(cached.token.clone());
            }
        }

        let refresh_token = SecretStore::get_async(SecretKey::YoutubeRefreshToken)
            .await
            .ok_or_else(|| KanalCastError::Auth {
                platform: "youtube".into(),
                message: "Missing YOUTUBE_REFRESH_TOKEN. Run `kanalcast auth youtube` first.".into(),
            })?;

        let resp = self
            .http
            .post("https://oauth2.googleapis.com/token")
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("refresh_token", refresh_token.as_str()),
                ("grant_type", "refresh_token"),
            ])
            .send()
            .await?;

        let status = resp.status();
        let text =
            crate::http::read_response_text_capped(resp, 2 * 1024 * 1024, "youtube").await?;
        let body: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        if !status.is_success() {
            let detail = if body.is_object() {
                extract_safe_json_error(&body)
            } else {
                error_snippet(&text, 300)
            };
            return Err(KanalCastError::Auth {
                platform: "youtube".into(),
                message: format!("Failed to refresh YouTube token ({status}): {detail}"),
            });
        }

        let access = body["access_token"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| KanalCastError::Auth {
                platform: "youtube".into(),
                message: "Empty access_token in Google OAuth response".into(),
            })?;
        let ttl_secs = body["expires_in"]
            .as_u64()
            .unwrap_or(3600)
            .saturating_sub(120)
            .clamp(60, 3500);
        *cache_guard = Some(CachedYoutubeToken {
            token: access.clone(),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(ttl_secs),
        });
        Ok(access)
    }

    /// Uploads a local MP4 via YouTube's Resumable Upload API (8 MiB chunks) with full metadata,
    /// native `publishAt` scheduling, optional custom thumbnail, `.srt` captions, and playlist add.
    pub async fn upload_video(
        &self,
        video_path: &Path,
        opts: &YoutubeOptions,
    ) -> Result<PublishOutcome> {
        if !video_path.exists() {
            return Err(KanalCastError::Validation(format!(
                "YouTube video file not found: {}",
                video_path.display()
            )));
        }

        let file_size = tokio::fs::metadata(video_path).await?.len();
        if file_size == 0 {
            return Err(KanalCastError::Validation(
                "YouTube video file is empty (0 bytes).".into(),
            ));
        }
        let access_token = self.refresh_access_token().await?;
        let mut notes = Vec::new();

        // Respect Google's post-2020 unverified-project lock transparently.
        let mut native_scheduled = false;
        let mut status_obj = serde_json::json!({
            "privacyStatus": opts.privacy_status,
            "selfDeclaredMadeForKids": opts.made_for_kids,
        });

        if opts.contains_synthetic_media {
            status_obj["containsSyntheticMedia"] = serde_json::json!(true);
        }

        if let Some(publish_at) = opts.publish_at {
            if self.audit_locked_private {
                status_obj["privacyStatus"] = serde_json::json!("private");
                notes.push(format!(
                    "Uploaded as PRIVATE (pre-audit mode). Set publish time {} in YouTube Studio or disable youtube_audit_locked_private after passing YouTube API Compliance Audit.",
                    publish_at.to_rfc3339()
                ));
            } else {
                // YouTube requires privacyStatus="private" when publishAt is specified.
                status_obj["privacyStatus"] = serde_json::json!("private");
                status_obj["publishAt"] = serde_json::json!(publish_at.to_rfc3339());
                native_scheduled = true;
            }
        } else if self.audit_locked_private && opts.privacy_status != "private" {
            status_obj["privacyStatus"] = serde_json::json!("private");
            notes.push(
                "Uploaded as PRIVATE (pre-audit mode). Switch visibility in YouTube Studio once checked."
                    .into(),
            );
        }

        let yt_lang = if opts.default_language.trim().is_empty()
            || opts.default_language.eq_ignore_ascii_case("auto")
        {
            "id"
        } else {
            opts.default_language.trim()
        };

        // Compose final Shorts description: ensure #Shorts discoverability and auto-link parent long-form video.
        let mut final_description = opts.description.clone();
        if opts.is_short {
            if let Some(ref raw_rel) = opts.related_video_id {
                if let Some(rel_id) = normalize_youtube_video_id(raw_rel) {
                    let link = format!("https://youtu.be/{rel_id}");
                    if !final_description.contains(&rel_id) {
                        if !final_description.trim().is_empty() {
                            final_description.push_str("\n\n");
                        }
                        final_description.push_str(&format!("Video lengkap: {link}"));
                    }
                }
            }
            if !opts.title.to_ascii_lowercase().contains("#shorts")
                && !final_description.to_ascii_lowercase().contains("#shorts")
            {
                if !final_description.trim().is_empty() {
                    final_description.push_str("\n\n");
                }
                final_description.push_str("#Shorts");
            }
        }

        let bounded_description: String = final_description.chars().take(5000).collect();
        let mut bounded_tags: Vec<String> = Vec::new();
        let mut tag_budget_used = 0usize;
        for raw_tag in &opts.tags {
            let tag = raw_tag.trim().trim_start_matches('#');
            if tag.is_empty() {
                continue;
            }
            let cost = tag.chars().count() + 1;
            if tag_budget_used + cost > 500 {
                break;
            }
            tag_budget_used += cost;
            bounded_tags.push(tag.to_string());
        }

        let metadata = serde_json::json!({
            "snippet": {
                "title": opts.title.chars().take(100).collect::<String>(),
                "description": bounded_description,
                "tags": bounded_tags,
                "categoryId": opts.category_id,
                "defaultLanguage": yt_lang,
                "defaultAudioLanguage": yt_lang,
            },
            "status": status_obj,
        });

        // Step 1: Initiate resumable upload session
        let init_resp = self
            .http
            .post("https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=id,snippet,status&notifySubscribers=true")
            .bearer_auth(&access_token)
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Type", "video/mp4")
            .header("X-Upload-Content-Length", file_size.to_string())
            .json(&metadata)
            .send()
            .await?;

        if !init_resp.status().is_success() {
            let st = init_resp.status();
            let text = init_resp.text().await.unwrap_or_default();
            return Err(KanalCastError::PlatformApi {
                platform: "youtube".into(),
                message: format!("Resumable init failed ({st}): {}", error_snippet(&text, 300)),
            });
        }

        let upload_uri_raw = init_resp
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "youtube".into(),
                message: "YouTube did not return resumable upload Location header.".into(),
            })?;
        let upload_uri =
            validate_https_url_hosts(upload_uri_raw, &["googleapis.com"], "YouTube upload URL")?
                .to_string();

        // Step 2: Stream file in 8 MiB chunks with bounded retry on transient 5xx/network drops
        let mut file = tokio::fs::File::open(video_path).await?;
        let mut offset: u64 = 0;
        let mut video_id = String::new();

        while offset < file_size {
            let chunk_len = ((file_size - offset) as usize).min(CHUNK_SIZE);
            let mut buf = vec![0u8; chunk_len];
            file.seek(std::io::SeekFrom::Start(offset)).await?;
            file.read_exact(&mut buf).await?;

            let end = offset + chunk_len as u64 - 1;
            let content_range = format!("bytes {offset}-{end}/{file_size}");
            // Build RequestBuilder once so retries use O(1) ref-counted Bytes clones via try_clone().
            let req_template = self
                .upload_http
                .put(&upload_uri)
                .bearer_auth(&access_token)
                .header("Content-Type", "video/mp4")
                .header("Content-Range", &content_range)
                .body(buf);

            let mut attempt = 0u8;
            let put_resp = loop {
                attempt += 1;
                let req = req_template.try_clone().ok_or_else(|| {
                    KanalCastError::Media("Failed to clone YouTube upload chunk request.".into())
                })?;
                let res = req.send().await;
                match res {
                    Ok(r) if (r.status().is_server_error() || r.status().as_u16() == 429) && attempt < 3 => {
                        let wait_secs = crate::http::parse_retry_after_secs(r.headers(), 60)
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

            let code = put_resp.status().as_u16();
            if code == 308 {
                if let Some(range) = put_resp.headers().get("range").and_then(|r| r.to_str().ok()) {
                    if let Some((_, hi)) = range.split_once('-') {
                        offset = hi.parse::<u64>().unwrap_or(end) + 1;
                        continue;
                    }
                }
                offset = end + 1;
            } else if code == 200 || code == 201 {
                let body: serde_json::Value = put_resp.json().await?;
                video_id = body["id"].as_str().unwrap_or_default().to_string();
                break;
            } else {
                let text = put_resp.text().await.unwrap_or_default();
                return Err(KanalCastError::PlatformApi {
                    platform: "youtube".into(),
                    message: format!(
                        "Chunk upload failed ({code}): {}",
                        error_snippet(&text, 300)
                    ),
                });
            }
        }

        if video_id.is_empty() {
            return Err(KanalCastError::PlatformApi {
                platform: "youtube".into(),
                message: "Upload finished without returning a video ID.".into(),
            });
        }

        // Step 3: Optional custom thumbnail
        if let Some(ref thumb) = opts.thumbnail_path {
            if let Err(e) = self
                .set_thumbnail(&access_token, &video_id, Path::new(thumb))
                .await
            {
                notes.push(format!("Thumbnail skipped: {e}"));
            }
        }

        // Step 4: Optional .srt caption track
        if let Some(ref srt) = opts.caption_srt_path {
            if let Err(e) = self
                .upload_caption(&access_token, &video_id, yt_lang, Path::new(srt))
                .await
            {
                notes.push(format!("Subtitle upload skipped: {e}"));
            }
        }

        // Step 5: Optional playlist assignment
        if let Some(ref playlist_id) = opts.playlist_id {
            if !playlist_id.trim().is_empty() {
                if let Err(e) = self
                    .add_to_playlist(&access_token, playlist_id.trim(), &video_id)
                    .await
                {
                    notes.push(format!("Playlist assignment skipped: {e}"));
                }
            }
        }

        // Step 6: Optional automated first comment (e.g., CTA or link to parent long-form video)
        if let Some(ref comment) = opts.first_comment {
            let trimmed = comment.trim();
            if !trimmed.is_empty() {
                if status_obj["privacyStatus"].as_str() == Some("private") {
                    notes.push(
                        "First comment skipped while video is Private (YouTube disables comments on Private videos)."
                            .into(),
                    );
                } else if let Err(e) = self
                    .post_top_level_comment(&access_token, &video_id, trimmed)
                    .await
                {
                    notes.push(format!("First comment skipped: {e}"));
                }
            }
        }

        if opts.is_short {
            notes.push(format!(
                "YouTube Studio (Related Video): https://studio.youtube.com/video/{video_id}/edit"
            ));
        }

        let release_url = if opts.is_short {
            format!("https://www.youtube.com/shorts/{video_id}")
        } else {
            format!("https://www.youtube.com/watch?v={video_id}")
        };

        Ok(PublishOutcome {
            platform: Platform::Youtube,
            release_url,
            remote_post_id: video_id,
            native_scheduled,
            notes,
        })
    }

    async fn set_thumbnail(&self, token: &str, video_id: &str, thumb_path: &Path) -> Result<()> {
        let ext = thumb_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let ct = match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            _ => {
                return Err(KanalCastError::Validation(format!(
                    "YouTube thumbnails must be JPG or PNG (got '.{ext}')."
                )));
            }
        };
        const MAX_YT_THUMB_BYTES: u64 = 2 * 1024 * 1024;
        let meta = tokio::fs::metadata(thumb_path).await?;
        if meta.len() == 0 || meta.len() > MAX_YT_THUMB_BYTES {
            return Err(KanalCastError::Validation(format!(
                "YouTube thumbnail must be non-empty and <= 2 MB (got {} bytes).",
                meta.len()
            )));
        }
        let bytes = tokio::fs::read(thumb_path).await?;
        let mut url =
            url::Url::parse("https://www.googleapis.com/upload/youtube/v3/thumbnails/set").unwrap();
        url.query_pairs_mut()
            .append_pair("videoId", video_id)
            .append_pair("uploadType", "media");
        let resp = self
            .http
            .post(url)
            .bearer_auth(token)
            .header("Content-Type", ct)
            .body(bytes)
            .send()
            .await?;
        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(KanalCastError::PlatformApi {
                platform: "youtube".into(),
                message: error_snippet(&text, 300),
            });
        }
        Ok(())
    }

    async fn upload_caption(
        &self,
        token: &str,
        video_id: &str,
        lang: &str,
        srt_path: &Path,
    ) -> Result<()> {
        const MAX_YT_SRT_BYTES: u64 = 16 * 1024 * 1024;
        let meta = tokio::fs::metadata(srt_path).await?;
        if meta.len() == 0 || meta.len() > MAX_YT_SRT_BYTES {
            return Err(KanalCastError::Validation(format!(
                "YouTube caption file must be non-empty and <= 16 MB (got {} bytes).",
                meta.len()
            )));
        }
        let srt_bytes = tokio::fs::read(srt_path).await?;
        let meta = serde_json::json!({
            "snippet": {
                "videoId": video_id,
                "language": lang,
                "name": format!("Subtitles ({lang})"),
                "isDraft": false
            }
        });
        // Google `uploadType=multipart` strictly requires `multipart/related` (RFC 2387),
        // not HTML `multipart/form-data`.
        let boundary = format!("kanalcast_{}", Uuid::new_v4().simple());
        let meta_json = meta.to_string();
        let mut body = Vec::with_capacity(meta_json.len() + srt_bytes.len() + 256);
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Type: application/json; charset=UTF-8\r\n\r\n");
        body.extend_from_slice(meta_json.as_bytes());
        body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
        body.extend_from_slice(&srt_bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let resp = self
            .http
            .post("https://www.googleapis.com/upload/youtube/v3/captions?part=snippet&uploadType=multipart")
            .bearer_auth(token)
            .header(
                "Content-Type",
                format!("multipart/related; boundary={boundary}"),
            )
            .body(body)
            .send()
            .await?;
        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(KanalCastError::PlatformApi {
                platform: "youtube".into(),
                message: error_snippet(&text, 300),
            });
        }
        Ok(())
    }

    async fn add_to_playlist(
        &self,
        token: &str,
        playlist_id: &str,
        video_id: &str,
    ) -> Result<()> {
        let resp = self
            .http
            .post("https://www.googleapis.com/youtube/v3/playlistItems?part=snippet")
            .bearer_auth(token)
            .json(&serde_json::json!({
                "snippet": {
                    "playlistId": playlist_id,
                    "resourceId": {
                        "kind": "youtube#video",
                        "videoId": video_id
                    }
                }
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(KanalCastError::PlatformApi {
                platform: "youtube".into(),
                message: error_snippet(&text, 300),
            });
        }
        Ok(())
    }

    async fn post_top_level_comment(
        &self,
        token: &str,
        video_id: &str,
        text: &str,
    ) -> Result<()> {
        let resp = self
            .http
            .post("https://www.googleapis.com/youtube/v3/commentThreads?part=snippet")
            .bearer_auth(token)
            .json(&serde_json::json!({
                "snippet": {
                    "videoId": video_id,
                    "topLevelComment": {
                        "snippet": {
                            "textOriginal": text
                        }
                    }
                }
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(KanalCastError::PlatformApi {
                platform: "youtube".into(),
                message: error_snippet(&body, 300),
            });
        }
        Ok(())
    }

    /// Fetches realtime trending videos from YouTube Data API v3 (`chart=mostPopular`, 1 quota unit).
    /// Fetches real-time YouTube `mostPopular` trending videos for a region and optional category.
    /// When YouTube does not maintain a dedicated `mostPopular` chart for `(region, category)`
    /// (which returns HTTP 404 `notFound`), transparently falls back to filtering the regional
    /// `mostPopular` feed and hydrating top-viewed videos from the past 7 days in that category.
    pub async fn fetch_trending_videos(
        &self,
        region_code: &str,
        category_id: Option<&str>,
        max_results: usize,
    ) -> Result<Vec<TrendingVideo>> {
        let (videos, _) = self
            .fetch_trending_videos_with_source(region_code, category_id, max_results)
            .await?;
        Ok(videos)
    }

    pub async fn fetch_trending_videos_with_source(
        &self,
        region_code: &str,
        category_id: Option<&str>,
        max_results: usize,
    ) -> Result<(Vec<TrendingVideo>, String)> {
        let token = self.refresh_access_token().await?;
        let clean_cat = category_id
            .map(str::trim)
            .filter(|c| !c.is_empty() && *c != "0" && c.chars().all(|ch| ch.is_ascii_digit()));
        let clamped = max_results.clamp(1, 50);

        let mut url = url::Url::parse("https://www.googleapis.com/youtube/v3/videos").unwrap();
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("part", "snippet,contentDetails,statistics");
            q.append_pair("chart", "mostPopular");
            q.append_pair("regionCode", region_code);
            q.append_pair("maxResults", &clamped.to_string());
            if let Some(cat) = clean_cat {
                q.append_pair("videoCategoryId", cat);
            }
        }

        let resp = self.http.get(url).bearer_auth(&token).send().await?;
        let status = resp.status();
        let body_text = resp.text().await?;

        if status.is_success() {
            let json: serde_json::Value = serde_json::from_str(&body_text)?;
            let items = json["items"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            let mut out = parse_trending_video_items(items, Utc::now());
            sort_trending_by_velocity(&mut out);
            return Ok((out, "youtube_most_popular_live".into()));
        }

        // YouTube Data API v3 returns 404 `notFound` when a region has no dedicated
        // `mostPopular` chart for the requested `videoCategoryId` (e.g. Education 27 in ID).
        if status.as_u16() == 404 {
            if let Some(cat) = clean_cat {
                let fallback = self
                    .fetch_category_rising_fallback(&token, region_code, cat, clamped)
                    .await?;
                return Ok((fallback, "youtube_category_rising_7d".into()));
            }
        }

        Err(KanalCastError::PlatformApi {
            platform: "youtube".into(),
            message: format!(
                "YouTube trending chart failed ({status}): {}",
                yt_error_summary(&body_text)
            ),
        })
    }

    async fn fetch_category_rising_fallback(
        &self,
        token: &str,
        region_code: &str,
        category_id: &str,
        max_results: usize,
    ) -> Result<Vec<TrendingVideo>> {
        let now = Utc::now();
        let mut collected: Vec<TrendingVideo> = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();

        // Step 1 (1 quota unit): scan regional `mostPopular` (up to 50) for matching category videos.
        let mut pop_url = url::Url::parse("https://www.googleapis.com/youtube/v3/videos").unwrap();
        pop_url
            .query_pairs_mut()
            .append_pair("part", "snippet,contentDetails,statistics")
            .append_pair("chart", "mostPopular")
            .append_pair("regionCode", region_code)
            .append_pair("maxResults", "50");
        if let Ok(resp) = self.http.get(pop_url).bearer_auth(token).send().await {
            if resp.status().is_success() {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    let items = json["items"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                    for v in parse_trending_video_items(items, now) {
                        if v.category_id == category_id && seen_ids.insert(v.video_id.clone()) {
                            collected.push(v);
                        }
                    }
                }
            }
        }

        // Step 2: if regional chart had fewer than 8 matching videos, query real recent
        // top-viewed videos in that exact category & region over the last 7 days.
        if collected.len() < 8 {
            let published_after = (now - chrono::Duration::days(7)).to_rfc3339();
            let mut search_url =
                url::Url::parse("https://www.googleapis.com/youtube/v3/search").unwrap();
            search_url
                .query_pairs_mut()
                .append_pair("part", "id")
                .append_pair("type", "video")
                .append_pair("videoCategoryId", category_id)
                .append_pair("regionCode", region_code)
                .append_pair("order", "viewCount")
                .append_pair("publishedAfter", &published_after)
                .append_pair("maxResults", &max_results.clamp(10, 25).to_string());

            let search_resp = self.http.get(search_url).bearer_auth(token).send().await?;
            if search_resp.status().is_success() {
                let search_json: serde_json::Value = search_resp.json().await?;
                let ids: Vec<String> = search_json["items"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|i| i["id"]["videoId"].as_str().map(String::from))
                            .filter(|id| !id.is_empty() && !seen_ids.contains(id))
                            .collect()
                    })
                    .unwrap_or_default();

                if !ids.is_empty() {
                    let mut vids_url =
                        url::Url::parse("https://www.googleapis.com/youtube/v3/videos").unwrap();
                    vids_url
                        .query_pairs_mut()
                        .append_pair("part", "snippet,contentDetails,statistics")
                        .append_pair("id", &ids.join(","));
                    let vids_resp = self.http.get(vids_url).bearer_auth(token).send().await?;
                    if vids_resp.status().is_success() {
                        let vids_json: serde_json::Value = vids_resp.json().await?;
                        let items = vids_json["items"]
                            .as_array()
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        for v in parse_trending_video_items(items, now) {
                            if seen_ids.insert(v.video_id.clone()) {
                                collected.push(v);
                            }
                        }
                    }
                }
            } else if collected.is_empty() {
                let st = search_resp.status();
                let err_body = search_resp.text().await.unwrap_or_default();
                return Err(KanalCastError::PlatformApi {
                    platform: "youtube".into(),
                    message: format!(
                        "YouTube has no dedicated trending chart for category {category_id} in {region_code}, and category search fallback failed ({st}): {}",
                        yt_error_summary(&err_body)
                    ),
                });
            }
        }

        sort_trending_by_velocity(&mut collected);
        collected.truncate(max_results);
        Ok(collected)
    }

    async fn yt_get_json(
        &self,
        url: url::Url,
        token: &str,
        context: &str,
    ) -> Result<serde_json::Value> {
        let resp = self.http.get(url).bearer_auth(token).send().await?;
        let status = resp.status();
        let body_text = resp.text().await?;
        if !status.is_success() {
            return Err(KanalCastError::PlatformApi {
                platform: "youtube".into(),
                message: format!("{context} failed ({status}): {}", yt_error_summary(&body_text)),
            });
        }
        serde_json::from_str(&body_text).map_err(|e| KanalCastError::PlatformApi {
            platform: "youtube".into(),
            message: format!("{context} returned invalid JSON: {e}"),
        })
    }

    /// Pulls recent channel videos + deep YouTube Analytics API v2 metrics (watch time, avg view %,
    /// traffic sources, and audience retention curve per video).
    pub async fn sync_analytics(&self, max_videos: usize) -> Result<Vec<VideoMetricSnapshot>> {
        let token = self.refresh_access_token().await?;

        // 1. Discover channel uploads playlist
        let chan_url = url::Url::parse(
            "https://www.googleapis.com/youtube/v3/channels?part=contentDetails&mine=true",
        )
        .unwrap();
        let chan = self
            .yt_get_json(chan_url, &token, "YouTube channel lookup")
            .await?;

        let uploads_playlist = chan["items"][0]["contentDetails"]["relatedPlaylists"]["uploads"]
            .as_str()
            .ok_or_else(|| KanalCastError::PlatformApi {
                platform: "youtube".into(),
                message: "No YouTube channel uploads playlist found for this account.".into(),
            })?;

        // 2. List latest uploaded video IDs
        let mut pl_url =
            url::Url::parse("https://www.googleapis.com/youtube/v3/playlistItems").unwrap();
        pl_url
            .query_pairs_mut()
            .append_pair("part", "contentDetails")
            .append_pair("playlistId", uploads_playlist)
            .append_pair("maxResults", &max_videos.clamp(1, 25).to_string());
        let pl = self
            .yt_get_json(pl_url, &token, "YouTube uploads playlistItems")
            .await?;

        let video_ids: Vec<String> = pl["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|i| i["contentDetails"]["videoId"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        if video_ids.is_empty() {
            return Ok(Vec::new());
        }

        // 3. Batch fetch snippet + statistics + contentDetails
        let mut vids_url =
            url::Url::parse("https://www.googleapis.com/youtube/v3/videos").unwrap();
        vids_url
            .query_pairs_mut()
            .append_pair("part", "snippet,statistics,contentDetails")
            .append_pair("id", &video_ids.join(","));
        let vids = self
            .yt_get_json(vids_url, &token, "YouTube videos analytics batch")
            .await?;

        let end_date = Utc::now().format("%Y-%m-%d").to_string();
        let start_date = (Utc::now() - chrono::Duration::days(180))
            .format("%Y-%m-%d")
            .to_string();

        let mut snapshots = Vec::new();
        let mut analytics_v2_forbidden = false;
        for item in vids["items"].as_array().cloned().unwrap_or_default() {
            let vid = item["id"].as_str().unwrap_or_default().to_string();
            let title = item["snippet"]["title"]
                .as_str()
                .unwrap_or("Untitled")
                .to_string();
            let published_at = item["snippet"]["publishedAt"]
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(Utc::now);

            let views = parse_u64(&item["statistics"]["viewCount"]);
            let likes = parse_u64(&item["statistics"]["likeCount"]);
            let comments = parse_u64(&item["statistics"]["commentCount"]);
            let duration_sec =
                parse_iso8601_duration(item["contentDetails"]["duration"].as_str().unwrap_or("PT0S"));

            // 4. Deep Analytics v2 per video concurrently (watch time, traffic sources, retention curve)
            let (watch_min, avg_dur, avg_pct, subs, shares, traffic_sources, retention_curve) =
                if analytics_v2_forbidden {
                    (0.0, 0.0, 0.0, 0, 0, HashMap::new(), Vec::new())
                } else {
                    let (core_res, traffic_res, retention_res) = tokio::join!(
                        self.fetch_video_core_analytics(&token, &vid, &start_date, &end_date),
                        self.fetch_traffic_sources(&token, &vid, &start_date, &end_date),
                        self.fetch_retention_curve(&token, &vid, &start_date, &end_date),
                    );
                    for res_err in [
                        core_res.as_ref().err(),
                        traffic_res.as_ref().err(),
                        retention_res.as_ref().err(),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        let msg = res_err.to_string();
                        if msg.contains("403") || msg.contains("401") || msg.contains("Forbidden") {
                            tracing::warn!(
                                "YouTube Analytics v2 unavailable ({}); skipping deep analytics for remaining videos in this sync.",
                                sanitize_error_text(&msg, 160)
                            );
                            analytics_v2_forbidden = true;
                            break;
                        }
                    }
                    let (w, ad, ap, s, sh) = core_res.unwrap_or((0.0, 0.0, 0.0, 0, 0));
                    (
                        w,
                        ad,
                        ap,
                        s,
                        sh,
                        traffic_res.unwrap_or_default(),
                        retention_res.unwrap_or_default(),
                    )
                };

            snapshots.push(VideoMetricSnapshot {
                id: format!("yt_{}_{}", vid, Utc::now().format("%Y%m%d")),
                platform: Platform::Youtube,
                remote_post_id: vid,
                title,
                published_at,
                captured_at: Utc::now(),
                views,
                likes,
                comments,
                shares,
                saves: 0,
                reach: views,
                watch_time_minutes: watch_min,
                avg_view_duration_sec: avg_dur,
                avg_view_percentage: avg_pct,
                duration_sec,
                subs_gained: subs,
                traffic_sources,
                retention_curve,
            });
        }

        Ok(snapshots)
    }

    async fn fetch_video_core_analytics(
        &self,
        token: &str,
        video_id: &str,
        start: &str,
        end: &str,
    ) -> Result<(f64, f64, f64, i64, u64)> {
        let mut url = url::Url::parse("https://youtubeanalytics.googleapis.com/v2/reports").unwrap();
        url.query_pairs_mut()
            .append_pair("ids", "channel==MINE")
            .append_pair("startDate", start)
            .append_pair("endDate", end)
            .append_pair(
                "metrics",
                "estimatedMinutesWatched,averageViewDuration,averageViewPercentage,subscribersGained,shares",
            )
            .append_pair("filters", &format!("video=={video_id}"));
        let json = self
            .yt_get_json(url, token, "YouTube Analytics core report")
            .await?;

        if let Some(row) = json["rows"].as_array().and_then(|r| r.first()) {
            Ok((
                row[0].as_f64().unwrap_or(0.0),
                row[1].as_f64().unwrap_or(0.0),
                row[2].as_f64().unwrap_or(0.0),
                row[3].as_i64().unwrap_or(0),
                row[4].as_u64().unwrap_or(0),
            ))
        } else {
            Ok((0.0, 0.0, 0.0, 0, 0))
        }
    }

    async fn fetch_traffic_sources(
        &self,
        token: &str,
        video_id: &str,
        start: &str,
        end: &str,
    ) -> Result<HashMap<String, f64>> {
        let mut url = url::Url::parse("https://youtubeanalytics.googleapis.com/v2/reports").unwrap();
        url.query_pairs_mut()
            .append_pair("ids", "channel==MINE")
            .append_pair("startDate", start)
            .append_pair("endDate", end)
            .append_pair("dimensions", "insightTrafficSourceType")
            .append_pair("metrics", "views")
            .append_pair("filters", &format!("video=={video_id}"))
            .append_pair("sort", "-views");
        let json = self
            .yt_get_json(url, token, "YouTube Analytics traffic sources")
            .await?;

        let rows = json["rows"].as_array().cloned().unwrap_or_default();
        let total: f64 = rows.iter().map(|r| r[1].as_f64().unwrap_or(0.0)).sum();
        let mut map = HashMap::new();
        if total > 0.0 {
            for r in rows {
                if let Some(src) = r[0].as_str() {
                    let pct = (r[1].as_f64().unwrap_or(0.0) / total) * 100.0;
                    map.insert(src.to_string(), (pct * 10.0).round() / 10.0);
                }
            }
        }
        Ok(map)
    }

    async fn fetch_retention_curve(
        &self,
        token: &str,
        video_id: &str,
        start: &str,
        end: &str,
    ) -> Result<Vec<RetentionPoint>> {
        let mut url = url::Url::parse("https://youtubeanalytics.googleapis.com/v2/reports").unwrap();
        url.query_pairs_mut()
            .append_pair("ids", "channel==MINE")
            .append_pair("startDate", start)
            .append_pair("endDate", end)
            .append_pair("dimensions", "elapsedVideoTimeRatio")
            .append_pair("metrics", "audienceWatchRatio")
            .append_pair("filters", &format!("video=={video_id}"))
            .append_pair("sort", "elapsedVideoTimeRatio");
        let json = self
            .yt_get_json(url, token, "YouTube Analytics retention curve")
            .await?;

        let rows = json["rows"].as_array().cloned().unwrap_or_default();
        // Downsample 100 buckets -> 20 crisp points for storage & charting
        let step = (rows.len() / 20).max(1);
        let mut points = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            if i % step == 0 || i + 1 == rows.len() {
                points.push(RetentionPoint {
                    elapsed_pct: (r[0].as_f64().unwrap_or(0.0) * 100.0 * 10.0).round() / 10.0,
                    watch_pct: (r[1].as_f64().unwrap_or(0.0) * 100.0 * 10.0).round() / 10.0,
                });
            }
        }
        Ok(points)
    }
}

fn parse_u64(v: &serde_json::Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
        .unwrap_or(0)
}

fn parse_iso8601_duration(iso: &str) -> f64 {
    if let Some(c) = iso8601_duration_re().captures(iso) {
        let h = c.get(1).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0);
        let m = c.get(2).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0);
        let s = c.get(3).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0);
        h * 3600.0 + m * 60.0 + s
    } else {
        0.0
    }
}

/// Extracts a clean YouTube video ID from either a raw ID or full YouTube / youtu.be / Shorts URL.
pub fn normalize_youtube_video_id(raw: &str) -> Option<String> {
    let is_valid_yt_id = |s: &str| {
        (8..=20).contains(&s.len())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        let host_ok = parsed
            .host_str()
            .map(|h| crate::http::host_matches_any_suffix(h, &["youtube.com", "youtu.be"]))
            .unwrap_or(false);
        if !host_ok {
            return None;
        }
        if let Some((_, v)) = parsed.query_pairs().find(|(k, _)| k == "v") {
            let id = v.trim();
            if is_valid_yt_id(id) {
                return Some(id.to_string());
            }
        }
        let segs: Vec<&str> = parsed
            .path_segments()
            .map(|s| s.filter(|p| !p.is_empty()).collect())
            .unwrap_or_default();
        if let Some(idx) = segs.iter().position(|s| *s == "shorts" || *s == "embed") {
            if let Some(id) = segs.get(idx + 1).filter(|id| is_valid_yt_id(id)) {
                return Some((*id).to_string());
            }
        }
        if parsed
            .host_str()
            .map(|h| h.eq_ignore_ascii_case("youtu.be"))
            .unwrap_or(false)
        {
            if let Some(id) = segs.first().filter(|id| is_valid_yt_id(id)) {
                return Some((*id).to_string());
            }
        }
        return None;
    }
    if is_valid_yt_id(trimmed) {
        return Some(trimmed.to_string());
    }
    None
}

fn parse_trending_video_items(items: &[serde_json::Value], now: DateTime<Utc>) -> Vec<TrendingVideo> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let video_id = item["id"].as_str().unwrap_or_default().to_string();
        if video_id.is_empty() {
            continue;
        }
        let snippet = &item["snippet"];
        let stats = &item["statistics"];
        let title = snippet["title"].as_str().unwrap_or("Untitled").to_string();
        let channel_title = snippet["channelTitle"].as_str().unwrap_or("").to_string();
        let published_at = snippet["publishedAt"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or(now);
        let duration_sec = parse_iso8601_duration(
            item["contentDetails"]["duration"]
                .as_str()
                .unwrap_or("PT0S"),
        );
        let views = parse_u64(&stats["viewCount"]);
        let likes = parse_u64(&stats["likeCount"]);
        let comments = parse_u64(&stats["commentCount"]);
        let age_hours = ((now - published_at).num_minutes().max(30) as f64) / 60.0;
        let views_per_hour = ((views as f64 / age_hours) * 10.0).round() / 10.0;
        let engagement_rate = if views > 0 {
            (((likes + comments) as f64 / views as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let tags: Vec<String> = snippet["tags"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .take(10)
                    .collect()
            })
            .unwrap_or_default();
        // Official YouTube Shorts threshold is strictly <= 180 seconds (3 minutes).
        let is_short = duration_sec > 0.0 && duration_sec <= 180.0;

        let raw_thumb = snippet["thumbnails"]["medium"]["url"]
            .as_str()
            .or_else(|| snippet["thumbnails"]["high"]["url"].as_str())
            .or_else(|| snippet["thumbnails"]["default"]["url"].as_str())
            .unwrap_or("");
        let thumbnail_url = if crate::http::validate_https_url_hosts(
            raw_thumb,
            &["ytimg.com", "ggpht.com"],
            "YouTube thumbnail URL",
        )
        .is_ok()
        {
            raw_thumb.to_string()
        } else {
            String::new()
        };

        out.push(TrendingVideo {
            video_id,
            title,
            channel_title,
            published_at,
            duration_sec,
            is_short,
            views,
            likes,
            comments,
            views_per_hour,
            engagement_rate,
            category_id: snippet["categoryId"].as_str().unwrap_or("0").to_string(),
            thumbnail_url,
            tags,
        });
    }
    out
}

fn yt_error_summary(body: &str) -> String {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(body) {
        let msg = crate::http::extract_safe_json_error(&val);
        if !msg.is_empty() && msg != "Request failed" {
            return msg;
        }
    }
    error_snippet(body, 220)
}

fn sort_trending_by_velocity(videos: &mut [TrendingVideo]) {
    videos.sort_by(|a, b| {
        b.views_per_hour
            .partial_cmp(&a.views_per_hour)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_trending_enforces_strict_shorts_duration_and_thumb_host() {
        let now = Utc::now();
        let items = vec![
            serde_json::json!({
                "id": "long1234567",
                "snippet": {
                    "title": "1 Hour Stream #shorts",
                    "channelTitle": "Chan",
                    "publishedAt": now.to_rfc3339(),
                    "categoryId": "27",
                    "tags": ["shorts"],
                    "thumbnails": { "medium": { "url": "https://i.ytimg.com/vi/long1234567/mqdefault.jpg" } }
                },
                "contentDetails": { "duration": "PT55M10S" },
                "statistics": { "viewCount": "5000", "likeCount": "100", "commentCount": "10" }
            }),
            serde_json::json!({
                "id": "short123456",
                "snippet": {
                    "title": "Quick Tip",
                    "channelTitle": "Chan",
                    "publishedAt": now.to_rfc3339(),
                    "categoryId": "27",
                    "thumbnails": { "medium": { "url": "https://evil.example/a.jpg" } }
                },
                "contentDetails": { "duration": "PT45S" },
                "statistics": { "viewCount": "2000", "likeCount": "50", "commentCount": "5" }
            }),
        ];
        let parsed = parse_trending_video_items(&items, now);
        assert_eq!(parsed.len(), 2);
        assert!(!parsed[0].is_short);
        assert_eq!(
            parsed[0].thumbnail_url,
            "https://i.ytimg.com/vi/long1234567/mqdefault.jpg"
        );
        assert!(parsed[1].is_short);
        assert!(parsed[1].thumbnail_url.is_empty());
    }
}
