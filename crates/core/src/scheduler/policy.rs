use super::ScheduleRequest;
use crate::config::{data_dir, validate_alert_webhook_url, AppConfig};
use crate::db::Database;
use crate::error::{KanalCastError, Result};
use crate::http::{api_client, sanitize_error_text, validate_https_url_hosts};
use crate::models::{
    JobAttemptRecord, JobStatus, PlatformPayload, PublishErrorCategory, ScheduledJob,
};
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const ALLOWED_RELEASE_HOSTS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "instagram.com",
    "facebook.com",
    "fb.watch",
    "threads.net",
    "threads.com",
    "tiktok.com",
];

pub fn validate_job_id(id: &str) -> Result<()> {
    let clean = id.trim();
    if clean.is_empty()
        || clean.len() > 64
        || !clean
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(KanalCastError::Validation("Invalid job ID format.".into()));
    }
    Ok(())
}

/// Strictly validates that an R2 object key belongs to the temporary `_media/<id>.mp4` prefix
/// so a tampered queue entry can never read, presign, or delete `_kanalcast/queue.bin` or other keys.
pub fn validate_r2_media_key(key: &str) -> Result<()> {
    let rest = key.strip_prefix("_media/").ok_or_else(|| {
        KanalCastError::Validation("Invalid R2 media key: must start with '_media/'.".into())
    })?;
    if !rest.ends_with(".mp4")
        || rest.contains('/')
        || rest.contains('\\')
        || rest.contains("..")
        || rest.len() > 80
    {
        return Err(KanalCastError::Validation(
            "Invalid R2 media key: forbidden path segment or extension.".into(),
        ));
    }
    let stem = rest.trim_end_matches(".mp4");
    if stem.is_empty()
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(KanalCastError::Validation(
            "Invalid R2 media key filename.".into(),
        ));
    }
    Ok(())
}

pub fn sanitize_release_url(raw: &str) -> Option<String> {
    validate_https_url_hosts(raw, ALLOWED_RELEASE_HOSTS, "release URL")
        .ok()
        .map(|u| u.to_string())
}

fn normalize_path_for_prefix_compare(path: &Path) -> PathBuf {
    let anchored = if path.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };
    let resolved = std::fs::canonicalize(&anchored).unwrap_or(anchored);
    #[cfg(windows)]
    {
        let raw = resolved.to_string_lossy();
        let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
        PathBuf::from(stripped.to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        resolved
    }
}

fn is_path_inside_data_dir(path: &Path) -> bool {
    let Ok(cfg_dir) = data_dir() else {
        return true;
    };
    let norm_dir = normalize_path_for_prefix_compare(&cfg_dir);
    let norm_target = normalize_path_for_prefix_compare(path);
    norm_target.starts_with(&norm_dir)
}

pub(super) fn reject_unsafe_asset_syntax(path: &Path, label: &str) -> Result<()> {
    crate::path_safety::reject_unsafe_local_path(path, label, false)
        .map_err(KanalCastError::Validation)
}

pub(super) fn validate_local_asset_path(path: &Path, allowed_exts: &[&str], label: &str) -> Result<()> {
    reject_unsafe_asset_syntax(path, label)?;
    let sym = std::fs::symlink_metadata(path).map_err(|_| {
        KanalCastError::Validation(format!("{label} file does not exist: {}", path.display()))
    })?;
    if sym.file_type().is_symlink() || !sym.file_type().is_file() {
        return Err(KanalCastError::Validation(format!(
            "Refusing symlink or non-file for {label}."
        )));
    }
    if is_path_inside_data_dir(path) {
        return Err(KanalCastError::Validation(format!(
            "Refusing to read {label} inside KanalCast config directory."
        )));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !allowed_exts.iter().any(|a| *a == ext) {
        return Err(KanalCastError::Validation(format!(
            "Unsupported {label} file extension '.{ext}'."
        )));
    }
    Ok(())
}

pub(super) fn local_video_ready(path: &Path) -> Result<bool> {
    reject_unsafe_asset_syntax(path, "video")?;
    if std::fs::symlink_metadata(path).is_err() {
        return Ok(false);
    }
    validate_local_asset_path(path, &["mp4", "mov", "mkv", "webm"], "video")?;
    Ok(true)
}

pub(super) fn is_terminal_status(st: JobStatus) -> bool {
    matches!(
        st,
        JobStatus::Published | JobStatus::ScheduledNative | JobStatus::Cancelled
    )
}

/// Classifies publish errors into structured categories and extracts any HTTP status code
/// so UI & schedulers can prevent duplicate posts on ambiguous network drops and suggest fixes.
pub fn classify_publish_error(err: &KanalCastError) -> (PublishErrorCategory, Option<u16>, String) {
    let raw = sanitize_error_text(&err.to_string(), 350);
    let lower = raw.to_ascii_lowercase();
    let http_status = extract_http_status_code(&lower);

    let category = match err {
        KanalCastError::Http(_) => PublishErrorCategory::NetworkAmbiguous,
        KanalCastError::Media(_) | KanalCastError::Validation(_) => {
            PublishErrorCategory::MediaInvalid
        }
        KanalCastError::Auth { .. } => PublishErrorCategory::AuthExpired,
        KanalCastError::Config(_) => PublishErrorCategory::PermissionDenied,
        _ => {
            if http_status == Some(401)
                || lower.contains("invalid_grant")
                || lower.contains("token expired")
                || lower.contains("session expired")
                || lower.contains("error validating access token")
                || lower.contains("sub:463")
                || lower.contains("[190")
                || lower.contains("(190")
                || (lower.contains("oauth") && lower.contains("expired"))
            {
                PublishErrorCategory::AuthExpired
            } else if http_status == Some(429)
                || lower.contains("rate limit")
                || lower.contains("too many requests")
                || lower.contains("spam_risk_too_many_posts")
                || lower.contains("[4/")
                || lower.contains("[17/")
                || lower.contains("[32/")
                || lower.contains("[613/")
            {
                PublishErrorCategory::RateLimited
            } else if lower.contains("quotaexceeded")
                || lower.contains("quota exceeded")
                || lower.contains("daily limit")
                || lower.contains("limit reached")
            {
                PublishErrorCategory::QuotaExceeded
            } else if http_status == Some(403)
                || lower.contains("permission")
                || lower.contains("unauthorized")
                || lower.contains("audit")
                || lower.contains("self_only")
            {
                PublishErrorCategory::PermissionDenied
            } else if lower.contains("timed out")
                || lower.contains("timeout")
                || lower.contains("connection reset")
                || lower.contains("broken pipe")
                || http_status.map(|c| c >= 500).unwrap_or(false)
            {
                PublishErrorCategory::NetworkAmbiguous
            } else if lower.contains("codec")
                || lower.contains("aspect ratio")
                || lower.contains("duration")
                || lower.contains("unsupported video")
                || lower.contains("file is empty")
            {
                PublishErrorCategory::MediaInvalid
            } else {
                PublishErrorCategory::Unknown
            }
        }
    };
    (category, http_status, raw)
}

fn extract_http_status_code(lower: &str) -> Option<u16> {
    for code in [400u16, 401, 403, 404, 413, 415, 422, 429, 500, 502, 503, 504] {
        let needle_paren = format!("({code}");
        let needle_space = format!(" {code} ");
        let needle_slash = format!("{code}/");
        if lower.contains(&needle_paren)
            || lower.contains(&needle_space)
            || lower.contains(&needle_slash)
        {
            return Some(code);
        }
    }
    None
}

pub(super) async fn send_failure_alert_webhook(
    cfg: &AppConfig,
    job: &ScheduledJob,
    category: PublishErrorCategory,
    safe_msg: &str,
) {
    let Ok(url) = validate_alert_webhook_url(&cfg.alert_webhook_url) else {
        return;
    };
    if url.is_empty() {
        return;
    }
    let job_short: String = job.id.chars().take(8).collect();
    let summary = format!(
        "[KanalCast] {} publish {} (job {}): [{}] {} | Hint: {}",
        job.platform,
        job.status.as_str(),
        job_short,
        category.as_str(),
        sanitize_error_text(safe_msg, 220),
        category.remediation_hint(),
    );
    let client = api_client();
    let lower = url.to_ascii_lowercase();
    if lower.contains("discord.com") || lower.contains("discordapp.com") {
        let _ = client
            .post(&url)
            .json(&serde_json::json!({ "content": summary }))
            .send()
            .await;
    } else if lower.contains("hooks.slack.com") || lower.contains("api.telegram.org") {
        let _ = client
            .post(&url)
            .json(&serde_json::json!({ "text": summary }))
            .send()
            .await;
    }
}

pub(super) fn record_attempt_safe(
    db: Option<&Database>,
    job: &ScheduledJob,
    http_status: Option<u16>,
    error_category: Option<PublishErrorCategory>,
    message: &str,
    outcome: &str,
) {
    if let Some(database) = db {
        let _ = database.record_job_attempt(&JobAttemptRecord {
            id: Uuid::new_v4().to_string(),
            job_id: job.id.clone(),
            profile_id: job.profile_id.clone(),
            attempt_no: job.attempts.max(1),
            attempted_at: Utc::now(),
            http_status,
            error_category,
            message: sanitize_error_text(message, 400),
            outcome: outcome.to_string(),
        });
    }
}

/// Converts any jobs left stuck in `Publishing` (e.g. after an abrupt app close/crash) into
/// `NeedsReview` so users can inspect/verify on the platform before retrying safely.
pub fn recover_stuck_publishing_jobs(db: &Database) -> usize {
    recover_stuck_publishing_jobs_before(db, None)
}

/// Converts stuck `Publishing` jobs whose `updated_at < started_before` (when provided) into
/// `NeedsReview`, preventing startup recovery from interrupting a publish triggered right after boot.
pub fn recover_stuck_publishing_jobs_before(
    db: &Database,
    started_before: Option<chrono::DateTime<Utc>>,
) -> usize {
    let Ok(jobs) = db.list_jobs(Some(JobStatus::Publishing)) else {
        return 0;
    };
    let stuck: Vec<ScheduledJob> = jobs
        .into_iter()
        .filter(|job| started_before.map(|cutoff| job.updated_at < cutoff).unwrap_or(true))
        .collect();
    if stuck.is_empty() {
        return 0;
    }
    let now = Utc::now();
    let msg = "Interrupted while publishing (app closed or crashed). Verify on the platform before retrying.";
    let updated: Vec<ScheduledJob> = stuck
        .into_iter()
        .map(|mut job| {
            job.status = JobStatus::NeedsReview;
            job.error_category = Some(PublishErrorCategory::NetworkAmbiguous);
            job.error_message = Some(msg.into());
            job.updated_at = now;
            record_attempt_safe(
                Some(db),
                &job,
                None,
                Some(PublishErrorCategory::NetworkAmbiguous),
                msg,
                "needs_review",
            );
            job
        })
        .collect();
    db.upsert_jobs_batch(&updated).unwrap_or(0)
}

pub(super) fn compute_idempotency_key(req: &ScheduleRequest) -> String {
    let mut hasher = Sha256::new();
    hasher.update(req.payload.platform().as_str().as_bytes());
    hasher.update(b"|");
    // Truncate to minute granularity so accidental rapid double-clicks produce the same key.
    hasher.update((req.scheduled_for.timestamp() / 60).to_le_bytes());
    hasher.update(b"|");
    hasher.update(req.local_video_path.trim().as_bytes());
    hasher.update(b"|");
    if let Ok(payload_json) = serde_json::to_vec(&req.payload) {
        hasher.update(&payload_json);
    }
    hex::encode(&hasher.finalize()[..16])
}


pub(super) fn payload_needs_video(payload: &PlatformPayload) -> bool {
    !matches!(payload, PlatformPayload::Threads(th) if !th.attach_video)
}
