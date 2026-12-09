use crate::config::{AppConfig, SecretKey, SecretStore};
use crate::error::{KanalCastError, Result};
use crate::http::{error_snippet, validate_r2_account_id, validate_r2_bucket};
use crate::models::{ScheduledJob, VideoMetricSnapshot};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use chrono::Utc;
use hmac::{Hmac, Mac};
use rand::RngCore;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE};
use sha2::{Digest, Sha256};
use std::path::Path;
use tokio::io::AsyncWriteExt;
use zeroize::Zeroize;

type HmacSha256 = Hmac<Sha256>;

const QUEUE_OBJECT_KEY: &str = "_kanalcast/queue.bin";
const ANALYTICS_OBJECT_KEY: &str = "_kanalcast/analytics.bin";
pub const DEFAULT_PRESIGN_EXPIRES_SECS: u64 = 2700; // 45 minutes

/// Lightweight Cloudflare R2 / S3-compatible client using pure-Rust AWS SigV4 signing.
/// Zero AWS SDK bloat; operates strictly against a 100% private R2 bucket (no `r2.dev` or public access):
/// 1. Direct SigV4 authenticated uploads/downloads for YouTube, TikTok, Instagram Reels, and Facebook cron jobs
/// 2. Short-lived on-demand R2 Presigned GET URLs for Threads video ingestion (auto-deleted post-publish)
/// 3. Private (and optionally AES-256-GCM encrypted) queue + analytics sync for public GitHub Actions repos
pub struct R2Client {
    http: reqwest::Client,
    account_id: String,
    bucket: String,
    access_key_id: String,
    secret_access_key: String,
    encryption_key: Option<[u8; 32]>,
    require_encryption: bool,
}

impl Drop for R2Client {
    fn drop(&mut self) {
        self.secret_access_key.zeroize();
        if let Some(ref mut key) = self.encryption_key {
            key.zeroize();
        }
    }
}

impl R2Client {
    pub fn from_config(cfg: &AppConfig) -> Result<Self> {
        Self::from_config_with_options(cfg, false)
    }

    pub async fn from_config_async(cfg: &AppConfig) -> Result<Self> {
        Self::from_config_with_options_async(cfg, false).await
    }

    pub async fn from_config_with_options_async(
        cfg: &AppConfig,
        require_encryption: bool,
    ) -> Result<Self> {
        if cfg.r2_account_id.is_empty() || cfg.r2_bucket.is_empty() {
            return Err(KanalCastError::Config(
                "Cloudflare R2 account_id and bucket must be configured.".into(),
            ));
        }
        let account_id = validate_r2_account_id(&cfg.r2_account_id)?.to_string();
        let bucket = validate_r2_bucket(&cfg.r2_bucket)?.to_string();
        let access_key_id = SecretStore::get_async(SecretKey::R2AccessKeyId)
            .await
            .ok_or_else(|| KanalCastError::Config("Missing R2_ACCESS_KEY_ID secret.".into()))?;
        let secret_access_key = SecretStore::get_async(SecretKey::R2SecretAccessKey)
            .await
            .ok_or_else(|| KanalCastError::Config("Missing R2_SECRET_ACCESS_KEY secret.".into()))?;

        let encryption_key = match SecretStore::get_async(SecretKey::QueueEncryptionKey).await {
            Some(hex_key) => Some(parse_hex_key(&hex_key)?),
            None if require_encryption => {
                return Err(KanalCastError::Crypto(
                    "KANALCAST_QUEUE_KEY is required when --require-encryption is enabled.".into(),
                ));
            }
            None => None,
        };

        Ok(Self {
            http: crate::http::upload_client(),
            account_id,
            bucket,
            access_key_id,
            secret_access_key,
            encryption_key,
            require_encryption,
        })
    }

    pub fn from_config_with_options(cfg: &AppConfig, require_encryption: bool) -> Result<Self> {
        if cfg.r2_account_id.is_empty() || cfg.r2_bucket.is_empty() {
            return Err(KanalCastError::Config(
                "Cloudflare R2 account_id and bucket must be configured.".into(),
            ));
        }
        let account_id = validate_r2_account_id(&cfg.r2_account_id)?.to_string();
        let bucket = validate_r2_bucket(&cfg.r2_bucket)?.to_string();
        let access_key_id = SecretStore::get(SecretKey::R2AccessKeyId)
            .ok_or_else(|| KanalCastError::Config("Missing R2_ACCESS_KEY_ID secret.".into()))?;
        let secret_access_key = SecretStore::get(SecretKey::R2SecretAccessKey)
            .ok_or_else(|| KanalCastError::Config("Missing R2_SECRET_ACCESS_KEY secret.".into()))?;

        let encryption_key = match SecretStore::get(SecretKey::QueueEncryptionKey) {
            Some(hex_key) => Some(parse_hex_key(&hex_key)?),
            None if require_encryption => {
                return Err(KanalCastError::Crypto(
                    "KANALCAST_QUEUE_KEY is required when --require-encryption is enabled.".into(),
                ));
            }
            None => None,
        };

        Ok(Self {
            http: crate::http::upload_client(),
            account_id,
            bucket,
            access_key_id,
            secret_access_key,
            encryption_key,
            require_encryption,
        })
    }

    fn host(&self) -> String {
        format!("{}.r2.cloudflarestorage.com", self.account_id)
    }

    fn encoded_canonical_uri(&self, key: &str) -> String {
        let clean = key.trim_start_matches('/');
        let encoded_key = clean
            .split('/')
            .map(aws_uri_encode)
            .collect::<Vec<_>>()
            .join("/");
        format!("/{}/{}", aws_uri_encode(&self.bucket), encoded_key)
    }

    fn object_url(&self, key: &str) -> String {
        format!("https://{}{}", self.host(), self.encoded_canonical_uri(key))
    }

    fn derive_signing_key(&self, date_stamp: &str) -> Vec<u8> {
        let region = "auto";
        let service = "s3";
        let k_date = hmac_sha256(
            format!("AWS4{}", self.secret_access_key).as_bytes(),
            date_stamp.as_bytes(),
        );
        let k_region = hmac_sha256(&k_date, region.as_bytes());
        let k_service = hmac_sha256(&k_region, service.as_bytes());
        hmac_sha256(&k_service, b"aws4_request")
    }

    /// Generates a short-lived AWS SigV4 Presigned GET URL directly against the private R2 S3 endpoint.
    /// The bucket stays 100% private (no `r2.dev` or public custom domain required) and the link expires automatically.
    pub fn presign_get_url(
        &self,
        key: &str,
        expires_secs: u64,
        response_content_type: Option<&str>,
    ) -> String {
        let now = Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date_stamp = now.format("%Y%m%d").to_string();
        let region = "auto";
        let service = "s3";
        let host = self.host();
        let canonical_uri = self.encoded_canonical_uri(key);
        let expires = expires_secs.clamp(60, 604_800);
        let credential_scope = format!("{date_stamp}/{region}/{service}/aws4_request");
        let credential = format!("{}/{}", self.access_key_id, credential_scope);

        let mut query_params: Vec<(&str, String)> = vec![
            ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".to_string()),
            ("X-Amz-Credential", credential),
            ("X-Amz-Date", amz_date.clone()),
            ("X-Amz-Expires", expires.to_string()),
            ("X-Amz-SignedHeaders", "host".to_string()),
        ];
        if let Some(ct) = response_content_type {
            if !ct.trim().is_empty() {
                query_params.push(("response-content-type", ct.trim().to_string()));
            }
        }
        // AWS SigV4 requires query parameters sorted strictly by encoded parameter name.
        query_params.sort_by(|a, b| a.0.cmp(b.0));

        let canonical_querystring = query_params
            .iter()
            .map(|(k, v)| format!("{}={}", aws_uri_encode(k), aws_uri_encode(v)))
            .collect::<Vec<_>>()
            .join("&");

        let canonical_headers = format!("host:{host}\n");
        let signed_headers = "host";
        let canonical_request = format!(
            "GET\n{canonical_uri}\n{canonical_querystring}\n{canonical_headers}\n{signed_headers}\nUNSIGNED-PAYLOAD"
        );
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );

        let k_signing = self.derive_signing_key(&date_stamp);
        let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));

        format!("https://{host}{canonical_uri}?{canonical_querystring}&X-Amz-Signature={signature}")
    }

    pub async fn put_bytes(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> Result<()> {
        let _ = self.put_bytes_if_match(key, bytes, content_type, None).await?;
        Ok(())
    }

    /// Uploads bytes to R2 with an optional `If-Match` ETag precondition.
    /// Returns `Ok(false)` on HTTP 412 Precondition Failed so callers can re-pull and merge.
    pub async fn put_bytes_if_match(
        &self,
        key: &str,
        bytes: Vec<u8>,
        content_type: &str,
        if_match: Option<&str>,
    ) -> Result<bool> {
        let payload_hash = sha256_hex(&bytes);
        let mut headers = self.sign_headers("PUT", key, &payload_hash, Some(content_type))?;
        if let Some(etag) = if_match.map(str::trim).filter(|e| !e.is_empty()) {
            headers.insert(
                reqwest::header::IF_MATCH,
                HeaderValue::from_str(etag).map_err(|e| KanalCastError::Storage(e.to_string()))?,
            );
        }
        let resp = self
            .http
            .put(self.object_url(key))
            .headers(headers)
            .body(bytes)
            .send()
            .await?;

        if resp.status().as_u16() == 412 {
            return Ok(false);
        }
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(KanalCastError::Storage(format!(
                "R2 PUT '{key}' failed ({status}): {}",
                error_snippet(&body, 300)
            )));
        }
        Ok(true)
    }

    pub async fn upload_media_file(&self, local_path: &Path, key: &str) -> Result<()> {
        let meta = tokio::fs::metadata(local_path).await?;
        let file_size = meta.len();
        let file = tokio::fs::File::open(local_path).await?;
        let content_type = match local_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "mp4" => "video/mp4",
            "mov" => "video/quicktime",
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            _ => "application/octet-stream",
        };
        let headers = self.sign_headers("PUT", key, "UNSIGNED-PAYLOAD", Some(content_type))?;
        let resp = self
            .http
            .put(self.object_url(key))
            .headers(headers)
            .header(reqwest::header::CONTENT_LENGTH, file_size)
            .body(reqwest::Body::from(file))
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(KanalCastError::Storage(format!(
                "R2 PUT '{key}' failed ({status}): {}",
                error_snippet(&body, 300)
            )));
        }
        Ok(())
    }

    pub async fn get_bytes(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.get_bytes_with_etag(key).await?.map(|(b, _)| b))
    }

    pub async fn get_bytes_with_etag(&self, key: &str) -> Result<Option<(Vec<u8>, Option<String>)>> {
        let payload_hash = sha256_hex(&[]);
        let headers = self.sign_headers("GET", key, &payload_hash, None)?;
        let resp = self
            .http
            .get(self.object_url(key))
            .headers(headers)
            .send()
            .await?;

        if resp.status().as_u16() == 404 {
            return Ok(None);
        }
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(KanalCastError::Storage(format!(
                "R2 GET '{key}' failed ({status}): {}",
                error_snippet(&body, 300)
            )));
        }
        let etag = resp
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        const MAX_R2_JSON_BYTES: usize = 32 * 1024 * 1024;
        let bytes =
            crate::http::read_response_bytes_capped(resp, MAX_R2_JSON_BYTES, "r2_get").await?;
        Ok(Some((bytes, etag)))
    }

    /// Streams an object directly from the private R2 bucket to a local file via SigV4 authenticated GET.
    pub async fn download_to_file(&self, key: &str, dest: &Path) -> Result<()> {
        let payload_hash = sha256_hex(&[]);
        let headers = self.sign_headers("GET", key, &payload_hash, None)?;
        let mut resp = self
            .http
            .get(self.object_url(key))
            .headers(headers)
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = crate::http::read_response_text_capped(resp, 256 * 1024, "r2_get")
                .await
                .unwrap_or_default();
            return Err(KanalCastError::Storage(format!(
                "R2 GET '{key}' failed ({status}): {}",
                error_snippet(&body, 300)
            )));
        }

        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let file_name = dest
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("download.bin");
        let tmp_dest = dest.with_file_name(format!(".{file_name}.{}.part", uuid::Uuid::new_v4()));
        let mut tmp_guard = crate::path_safety::TempFileGuard::new(tmp_dest.clone());
        {
            let mut file = tokio::fs::File::create(&tmp_dest).await?;
            while let Some(chunk) = resp.chunk().await? {
                file.write_all(&chunk).await?;
            }
            file.flush().await?;
            file.sync_all().await?;
        }
        let tmp_clone = tmp_dest.clone();
        let dest_clone = dest.to_path_buf();
        tokio::task::spawn_blocking(move || {
            crate::config::atomic_rename_with_retry(&tmp_clone, &dest_clone)
        })
        .await
        .map_err(|e| KanalCastError::Storage(format!("R2 download rename failed: {e}")))??;
        tmp_guard.disarm();
        Ok(())
    }

    pub async fn delete_object(&self, key: &str) -> Result<()> {
        let payload_hash = sha256_hex(&[]);
        let headers = self.sign_headers("DELETE", key, &payload_hash, None)?;
        let resp = self
            .http
            .delete(self.object_url(key))
            .headers(headers)
            .send()
            .await?;

        if resp.status().as_u16() == 404 || resp.status().is_success() {
            return Ok(());
        }
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Err(KanalCastError::Storage(format!(
            "R2 DELETE '{key}' failed ({status}): {}",
            error_snippet(&body, 300)
        )))
    }

    /// Uploads the private scheduled job queue to R2 (AES-256-GCM encrypted when `KANALCAST_QUEUE_KEY` is set)
    /// so GitHub Actions cron can publish from a public repo without leaking titles or URLs into git.
    pub async fn push_queue(&self, jobs: &[ScheduledJob]) -> Result<()> {
        let _ = self.push_queue_if_match(jobs, None).await?;
        Ok(())
    }

    pub async fn push_queue_if_match(
        &self,
        jobs: &[ScheduledJob],
        if_match: Option<&str>,
    ) -> Result<bool> {
        let plain = serde_json::to_vec(jobs)?;
        let payload = self.seal_blob(QUEUE_OBJECT_KEY, &plain)?;
        self.put_bytes_if_match(
            QUEUE_OBJECT_KEY,
            payload,
            "application/octet-stream",
            if_match,
        )
        .await
    }

    pub async fn pull_queue(&self) -> Result<Vec<ScheduledJob>> {
        Ok(self.pull_queue_with_etag().await?.0)
    }

    pub async fn pull_queue_with_etag(&self) -> Result<(Vec<ScheduledJob>, Option<String>)> {
        let Some((blob, etag)) = self.get_bytes_with_etag(QUEUE_OBJECT_KEY).await? else {
            return Ok((Vec::new(), None));
        };
        let plain = self.open_blob(QUEUE_OBJECT_KEY, &blob)?;
        Ok((serde_json::from_slice(&plain)?, etag))
    }

    pub async fn push_analytics(&self, snaps: &[VideoMetricSnapshot]) -> Result<()> {
        let plain = serde_json::to_vec(snaps)?;
        let payload = self.seal_blob(ANALYTICS_OBJECT_KEY, &plain)?;
        self.put_bytes(ANALYTICS_OBJECT_KEY, payload, "application/octet-stream")
            .await
    }

    pub async fn pull_analytics(&self) -> Result<Vec<VideoMetricSnapshot>> {
        let Some(blob) = self.get_bytes(ANALYTICS_OBJECT_KEY).await? else {
            return Ok(Vec::new());
        };
        let plain = self.open_blob(ANALYTICS_OBJECT_KEY, &blob)?;
        Ok(serde_json::from_slice(&plain)?)
    }

    fn seal_blob(&self, object_key: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
        if let Some(key) = &self.encryption_key {
            seal_aes256_gcm_with_aad(key, object_key.as_bytes(), plaintext)
        } else {
            Ok(plaintext.to_vec())
        }
    }

    fn open_blob(&self, object_key: &str, blob: &[u8]) -> Result<Vec<u8>> {
        if blob.starts_with(b"KCENC2") {
            let key = self.encryption_key.as_ref().ok_or_else(|| {
                KanalCastError::Crypto(
                    "Remote R2 blob is encrypted; set KANALCAST_QUEUE_KEY to decrypt.".into(),
                )
            })?;
            open_aes256_gcm_with_aad(key, object_key.as_bytes(), blob)
        } else if blob.starts_with(b"KCENC1") {
            if self.require_encryption {
                return Err(KanalCastError::Crypto(
                    "Refusing legacy KCENC1 R2 blob (missing AAD) while --require-encryption is enabled; re-sync queue with KCENC2."
                        .into(),
                ));
            }
            let key = self.encryption_key.as_ref().ok_or_else(|| {
                KanalCastError::Crypto(
                    "Remote R2 blob is encrypted; set KANALCAST_QUEUE_KEY to decrypt.".into(),
                )
            })?;
            open_aes256_gcm(key, blob)
        } else if self.encryption_key.is_some() {
            Err(KanalCastError::Crypto(
                "Refusing unencrypted R2 blob while KANALCAST_QUEUE_KEY encryption is enabled."
                    .into(),
            ))
        } else {
            Ok(blob.to_vec())
        }
    }

    fn sign_headers(
        &self,
        method: &str,
        key: &str,
        payload_hash: &str,
        content_type: Option<&str>,
    ) -> Result<HeaderMap> {
        let now = Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date_stamp = now.format("%Y%m%d").to_string();
        let region = "auto";
        let service = "s3";
        let host = self.host();
        let canonical_uri = self.encoded_canonical_uri(key);

        let canonical_headers = format!(
            "host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
        );
        let signed_headers = "host;x-amz-content-sha256;x-amz-date";
        let canonical_request =
            format!("{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}");

        let credential_scope = format!("{date_stamp}/{region}/{service}/aws4_request");
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );

        let k_signing = self.derive_signing_key(&date_stamp);
        let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));

        let auth = format!(
            "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
            self.access_key_id, credential_scope, signed_headers, signature
        );

        let mut headers = HeaderMap::new();
        headers.insert(
            "host",
            HeaderValue::from_str(&host).map_err(|e| KanalCastError::Storage(e.to_string()))?,
        );
        headers.insert(
            "x-amz-date",
            HeaderValue::from_str(&amz_date)
                .map_err(|e| KanalCastError::Storage(e.to_string()))?,
        );
        headers.insert(
            "x-amz-content-sha256",
            HeaderValue::from_str(payload_hash)
                .map_err(|e| KanalCastError::Storage(e.to_string()))?,
        );
        headers.insert(
            "authorization",
            HeaderValue::from_str(&auth).map_err(|e| KanalCastError::Storage(e.to_string()))?,
        );
        if let Some(ct) = content_type {
            headers.insert(
                CONTENT_TYPE,
                HeaderValue::from_str(ct).map_err(|e| KanalCastError::Storage(e.to_string()))?,
            );
        }
        Ok(headers)
    }
}

fn aws_uri_encode(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for &b in segment.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key).expect("HMAC accepts any key size");
    mac.update(msg);
    mac.finalize().into_bytes().to_vec()
}

pub fn parse_hex_key(hex_str: &str) -> Result<[u8; 32]> {
    let mut raw = hex::decode(hex_str.trim())
        .map_err(|e| KanalCastError::Crypto(format!("Invalid hex queue key: {e}")))?;
    if raw.len() != 32 {
        raw.zeroize();
        return Err(KanalCastError::Crypto(
            "KANALCAST_QUEUE_KEY must be 64 hex characters (32 bytes).".into(),
        ));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&raw);
    raw.zeroize();
    Ok(key)
}

pub fn seal_aes256_gcm(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| KanalCastError::Crypto(e.to_string()))?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(nonce, plaintext)
        .map_err(|e| KanalCastError::Crypto(format!("AES-GCM encrypt failed: {e}")))?;
    let mut out = Vec::with_capacity(6 + 12 + ct.len());
    out.extend_from_slice(b"KCENC1");
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

pub fn open_aes256_gcm(key: &[u8; 32], blob: &[u8]) -> Result<Vec<u8>> {
    if blob.len() < 18 || !blob.starts_with(b"KCENC1") {
        return Err(KanalCastError::Crypto("Malformed encrypted blob".into()));
    }
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| KanalCastError::Crypto(e.to_string()))?;
    let nonce = Nonce::from_slice(&blob[6..18]);
    cipher
        .decrypt(nonce, &blob[18..])
        .map_err(|_| KanalCastError::Crypto("AES-GCM decryption failed (wrong key?)".into()))
}

/// Authenticated AES-256-GCM encryption binding the object key (`aad`) + magic header (`KCENC2`)
/// so encrypted blobs cannot be swapped across different R2 object keys.
pub fn seal_aes256_gcm_with_aad(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| KanalCastError::Crypto(e.to_string()))?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let mut full_aad = Vec::with_capacity(6 + aad.len());
    full_aad.extend_from_slice(b"KCENC2");
    full_aad.extend_from_slice(aad);
    let ct = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad: &full_aad,
            },
        )
        .map_err(|e| KanalCastError::Crypto(format!("AES-GCM encrypt failed: {e}")))?;
    let mut out = Vec::with_capacity(6 + 12 + ct.len());
    out.extend_from_slice(b"KCENC2");
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

pub fn open_aes256_gcm_with_aad(key: &[u8; 32], aad: &[u8], blob: &[u8]) -> Result<Vec<u8>> {
    if blob.len() < 18 || !blob.starts_with(b"KCENC2") {
        return Err(KanalCastError::Crypto("Malformed KCENC2 encrypted blob".into()));
    }
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| KanalCastError::Crypto(e.to_string()))?;
    let nonce = Nonce::from_slice(&blob[6..18]);
    let mut full_aad = Vec::with_capacity(6 + aad.len());
    full_aad.extend_from_slice(b"KCENC2");
    full_aad.extend_from_slice(aad);
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: &blob[18..],
                aad: &full_aad,
            },
        )
        .map_err(|_| {
            KanalCastError::Crypto("AES-GCM decryption failed (wrong key or mismatched object AAD)".into())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_r2() -> R2Client {
        R2Client {
            http: reqwest::Client::new(),
            account_id: "acc123".into(),
            bucket: "kanalcast-private".into(),
            access_key_id: "AKIAEXAMPLE".into(),
            secret_access_key: "secret-example-key".into(),
            encryption_key: None,
            require_encryption: false,
        }
    }

    #[test]
    fn aes_gcm_queue_encryption_roundtrip() {
        let key = [0x42u8; 32];
        let msg = br#"[{"id":"job-1","title":"Secret Draft"}]"#;
        let sealed = seal_aes256_gcm(&key, msg).unwrap();
        assert!(sealed.starts_with(b"KCENC1"));
        assert!(!sealed.windows(6).any(|w| w == b"Secret"));
        let opened = open_aes256_gcm(&key, &sealed).unwrap();
        assert_eq!(opened, msg);
    }

    #[test]
    fn aes_gcm_kcenc2_enforces_object_aad_binding() {
        let key = [0x99u8; 32];
        let msg = br#"{"jobs":["secret"]}"#;
        let sealed = seal_aes256_gcm_with_aad(&key, b"_kanalcast/queue.bin", msg).unwrap();
        assert!(sealed.starts_with(b"KCENC2"));
        let opened = open_aes256_gcm_with_aad(&key, b"_kanalcast/queue.bin", &sealed).unwrap();
        assert_eq!(opened, msg);
        // Swapping ciphertext to a different R2 object key must fail authentication.
        assert!(open_aes256_gcm_with_aad(&key, b"_kanalcast/analytics.bin", &sealed).is_err());
    }

    #[test]
    fn presign_get_url_matches_sigv4_query_format() {
        let r2 = dummy_r2();
        let url = r2.presign_get_url("_media/job-1.mp4", 2700, Some("video/mp4"));
        assert!(url.starts_with(
            "https://acc123.r2.cloudflarestorage.com/kanalcast-private/_media/job-1.mp4?"
        ));
        assert!(url.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"));
        assert!(url.contains("X-Amz-Expires=2700"));
        assert!(url.contains("X-Amz-SignedHeaders=host"));
        assert!(url.contains("response-content-type=video%2Fmp4"));

        let query = url.split_once('?').unwrap().1;
        let keys: Vec<&str> = query
            .split('&')
            .map(|kv| kv.split_once('=').unwrap().0)
            .collect();
        assert_eq!(keys.last(), Some(&"X-Amz-Signature"));
        let signed_keys = &keys[..keys.len() - 1];
        let mut sorted = signed_keys.to_vec();
        sorted.sort();
        assert_eq!(signed_keys, sorted.as_slice());

        let sig = query.rsplit_once("X-Amz-Signature=").unwrap().1;
        assert_eq!(sig.len(), 64);
        assert!(sig.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn presign_get_url_clamps_expiration_bounds() {
        let r2 = dummy_r2();
        let low = r2.presign_get_url("_media/a.mp4", 5, None);
        assert!(low.contains("X-Amz-Expires=60"));
        let high = r2.presign_get_url("_media/a.mp4", 999_999, None);
        assert!(high.contains("X-Amz-Expires=604800"));
    }
}
