use crate::config::{data_dir, validate_alert_webhook_url, AppConfig};
use crate::db::Database;
use crate::error::{KanalCastError, Result};
use crate::http::{
    api_client, kanalcast_temp_dir, sanitize_error_text, validate_https_url_hosts,
};
use crate::models::{
    JobAttemptRecord, JobStatus, Platform, PlatformPayload, PublishErrorCategory, PublishOutcome,
    ScheduledJob, VideoMetricSnapshot, YoutubeTrendingPulse, YoutubeTrendingSample,
};
use crate::platforms::meta::{MediaSource, MetaClient};
use crate::platforms::threads::ThreadsClient;
use crate::platforms::tiktok::TiktokClient;
use crate::platforms::youtube::YoutubeClient;
use crate::storage::{R2Client, DEFAULT_PRESIGN_EXPIRES_SECS};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use uuid::Uuid;

static QUEUE_RUN_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

const ALLOWED_RELEASE_HOSTS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "instagram.com",
    "facebook.com",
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

fn reject_unsafe_asset_syntax(path: &Path, label: &str) -> Result<()> {
    crate::path_safety::reject_unsafe_local_path(path, label, false)
        .map_err(KanalCastError::Validation)
}

fn validate_local_asset_path(path: &Path, allowed_exts: &[&str], label: &str) -> Result<()> {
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

fn local_video_ready(path: &Path) -> Result<bool> {
    reject_unsafe_asset_syntax(path, "video")?;
    if std::fs::symlink_metadata(path).is_err() {
        return Ok(false);
    }
    validate_local_asset_path(path, &["mp4", "mov", "mkv", "webm"], "video")?;
    Ok(true)
}

fn is_terminal_status(st: JobStatus) -> bool {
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

async fn send_failure_alert_webhook(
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

fn record_attempt_safe(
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
/// `NeedsReview` on startup so users can inspect/verify on the platform before retrying safely.
pub fn recover_stuck_publishing_jobs(db: &Database) -> usize {
    let Ok(jobs) = db.list_jobs(Some(JobStatus::Publishing)) else {
        return 0;
    };
    if jobs.is_empty() {
        return 0;
    }
    let now = Utc::now();
    let msg = "Interrupted while publishing (app closed or crashed). Verify on the platform before retrying.";
    let updated: Vec<ScheduledJob> = jobs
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

/// Reconciles local SQLite jobs with the remote Cloudflare R2 queue so Desktop and
/// GitHub Actions Cron never overwrite each other's published/cancelled status or double-publish.
pub fn merge_job_lists(
    local: Vec<ScheduledJob>,
    remote: Vec<ScheduledJob>,
    deleted_ids: &[&str],
) -> Vec<ScheduledJob> {
    let deleted: HashSet<&str> = deleted_ids.iter().copied().collect();
    let mut merged: HashMap<String, ScheduledJob> = HashMap::new();

    for job in local {
        if !deleted.contains(job.id.as_str()) {
            merged.insert(job.id.clone(), job);
        }
    }

    for mut rjob in remote {
        if deleted.contains(rjob.id.as_str()) || validate_job_id(&rjob.id).is_err() {
            continue;
        }
        if let Some(ref key) = rjob.r2_object_key {
            if validate_r2_media_key(key).is_err() {
                rjob.r2_object_key = None;
            }
        }
        // Ensure platform matches payload so tampered remote records cannot misclassify platform.
        rjob.platform = rjob.payload.platform();
        // Never trust filesystem paths supplied by the remote R2 queue; only local records
        // created on this machine may reference local files.
        rjob.local_video_path = None;
        if let PlatformPayload::Youtube(ref mut yt) = rjob.payload {
            yt.thumbnail_path = None;
            yt.caption_srt_path = None;
        }
        rjob.release_url = rjob
            .release_url
            .as_deref()
            .and_then(sanitize_release_url);
        match merged.get(&rjob.id) {
            None => {
                merged.insert(rjob.id.clone(), rjob);
            }
            Some(ljob) => {
                let r_term = is_terminal_status(rjob.status);
                let l_term = is_terminal_status(ljob.status);
                // Terminal states (Published / ScheduledNative / Cancelled) are sticky against
                // non-terminal states. NeedsReview is also sticky against ScheduledQueue/Draft so
                // another runner can never revert an uncertain publish back to auto-retry.
                let l_review_blocks_remote = ljob.status == JobStatus::NeedsReview
                    && matches!(rjob.status, JobStatus::ScheduledQueue | JobStatus::Draft);
                let r_review_blocks_local = rjob.status == JobStatus::NeedsReview
                    && matches!(ljob.status, JobStatus::ScheduledQueue | JobStatus::Draft);
                let take_remote = if (r_term && !l_term) || (!l_term && r_review_blocks_local) {
                    true
                } else if (l_term && !r_term) || l_review_blocks_remote {
                    false
                } else {
                    rjob.updated_at > ljob.updated_at
                };
                if take_remote {
                    // Preserve this machine's original local asset paths if the job already existed locally.
                    rjob.local_video_path = ljob.local_video_path.clone();
                    if let (PlatformPayload::Youtube(ref mut ryt), PlatformPayload::Youtube(ref lyt)) =
                        (&mut rjob.payload, &ljob.payload)
                    {
                        ryt.thumbnail_path = lyt.thumbnail_path.clone();
                        ryt.caption_srt_path = lyt.caption_srt_path.clone();
                    }
                    merged.insert(rjob.id.clone(), rjob);
                }
            }
        }
    }

    let mut out: Vec<ScheduledJob> = merged.into_values().collect();
    out.sort_by_key(|j| j.scheduled_for);
    out
}

/// Pulls remote R2 queue, reconciles with local SQLite, persists remote updates locally, and pushes merged state
/// using optimistic ETag CAS (`If-Match`) so concurrent Desktop & CI Cron writers never clobber each other.
pub async fn sync_queue_with_r2(
    db: &Database,
    cfg: &AppConfig,
    deleted_ids: &[&str],
) -> Result<()> {
    let _queue_guard = QUEUE_RUN_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    sync_queue_with_r2_unlocked(db, cfg, deleted_ids).await
}

async fn sync_queue_with_r2_unlocked(
    db: &Database,
    cfg: &AppConfig,
    deleted_ids: &[&str],
) -> Result<()> {
    let Ok(r2) = R2Client::from_config(cfg) else {
        return Ok(());
    };
    const MAX_CAS_ATTEMPTS: usize = 6;
    for attempt in 0..MAX_CAS_ATTEMPTS {
        let (remote, etag) = r2.pull_queue_with_etag().await?;
        let local = db.list_jobs(None)?;
        let merged = merge_job_lists(local, remote, deleted_ids);
        let _ = db.upsert_jobs_batch(&merged);
        if r2.push_queue_if_match(&merged, etag.as_deref()).await? {
            return Ok(());
        }
        if attempt + 1 < MAX_CAS_ATTEMPTS {
            let backoff_ms = 60u64.saturating_mul((attempt as u64) + 1);
            tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
        }
    }
    Err(KanalCastError::Storage(
        "R2 queue sync encountered repeated concurrent ETag conflicts; please retry shortly.".into(),
    ))
}

fn compute_idempotency_key(req: &ScheduleRequest) -> String {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleRequest {
    pub project_id: Option<String>,
    pub local_video_path: String,
    pub scheduled_for: DateTime<Utc>,
    pub payload: PlatformPayload,
    /// When true, forces GitHub Actions R2 queue even if platform supports native scheduling.
    pub force_queue: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueRunSummary {
    pub checked: usize,
    pub published: usize,
    pub failed: usize,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsSyncSummary {
    pub synced_count: usize,
    pub per_platform: Vec<(String, usize, Option<String>)>,
}

fn payload_needs_video(payload: &PlatformPayload) -> bool {
    !matches!(payload, PlatformPayload::Threads(th) if !th.attach_video)
}

/// Schedules or immediately publishes a job across YouTube, Instagram, TikTok, Facebook, or Threads.
/// - YouTube & Facebook dispatch natively when possible (so your PC can shut down immediately).
/// - Threads text-only posts require zero Cloudflare R2 for immediate publish.
/// - Future Instagram, TikTok, and Threads jobs stage media (when attached) into Cloudflare R2
///   and sync the encrypted queue for GitHub Actions cron execution.
pub async fn schedule_job(
    db: &Database,
    cfg: &AppConfig,
    req: ScheduleRequest,
) -> Result<ScheduledJob> {
    let _queue_guard = QUEUE_RUN_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let idemp_key = compute_idempotency_key(&req);
    if let Some(existing) = db.find_active_job_by_idempotency_key(&idemp_key)? {
        return Ok(existing);
    }

    let now = Utc::now();
    let platform = req.payload.platform();
    let is_future = req.scheduled_for > now + chrono::Duration::minutes(2);
    let needs_video = payload_needs_video(&req.payload);

    let local_video_path = if req.local_video_path.trim().is_empty() {
        None
    } else {
        Some(req.local_video_path.clone())
    };

    let mut job = ScheduledJob {
        id: Uuid::new_v4().to_string(),
        project_id: req.project_id,
        profile_id: "default".into(),
        platform,
        status: JobStatus::Draft,
        scheduled_for: req.scheduled_for,
        local_video_path,
        r2_object_key: None,
        remote_video_url: None,
        payload: req.payload,
        remote_post_id: None,
        release_url: None,
        error_message: None,
        error_category: None,
        idempotency_key: Some(idemp_key),
        attempts: 0,
        created_at: now,
        updated_at: now,
    };

    // Case 1: Immediate publish OR native platform scheduling (YouTube / Facebook)
    let use_native_now = !req.force_queue && (!is_future || platform.supports_native_schedule());
    if use_native_now {
        if is_future {
            match &mut job.payload {
                PlatformPayload::Youtube(ref mut yt) => yt.publish_at = Some(job.scheduled_for),
                PlatformPayload::Facebook(ref mut fb) => {
                    fb.scheduled_publish_time = Some(job.scheduled_for)
                }
                _ => {}
            }
        }

        job.status = JobStatus::Publishing;
        job.attempts += 1;
        job.updated_at = Utc::now();
        db.upsert_job(&job)?;

        match execute_job_publish(cfg, &mut job, false).await {
            Ok(outcome) => {
                job.remote_post_id = Some(outcome.remote_post_id);
                job.release_url = sanitize_release_url(&outcome.release_url);
                job.status = if outcome.native_scheduled {
                    JobStatus::ScheduledNative
                } else {
                    JobStatus::Published
                };
                job.error_category = None;
                let note_msg = if outcome.notes.is_empty() {
                    "Published successfully.".to_string()
                } else {
                    let s = sanitize_error_text(&outcome.notes.join(" | "), 400);
                    job.error_message = Some(s.clone());
                    s
                };
                cleanup_r2_if_any(cfg, &mut job).await;
                job.updated_at = Utc::now();
                db.upsert_job(&job)?;
                record_attempt_safe(Some(db), &job, Some(200), None, &note_msg, "ok");
                return Ok(job);
            }
            Err(err) => {
                let (cat, http_code, safe_err) = classify_publish_error(&err);
                job.status = if cat == PublishErrorCategory::NetworkAmbiguous {
                    JobStatus::NeedsReview
                } else {
                    JobStatus::Failed
                };
                job.error_category = Some(cat);
                job.error_message = Some(safe_err.clone());
                job.updated_at = Utc::now();
                db.upsert_job(&job)?;
                record_attempt_safe(
                    Some(db),
                    &job,
                    http_code,
                    Some(cat),
                    &safe_err,
                    if job.status == JobStatus::NeedsReview {
                        "needs_review"
                    } else {
                        "failed"
                    },
                );
                send_failure_alert_webhook(cfg, &job, cat, &safe_err).await;
                return Err(err);
            }
        }
    }

    // Case 2: Future non-native job (Instagram Reels / TikTok / Threads / forced queue) -> stage media + queue
    if needs_video {
        let local_path = Path::new(&req.local_video_path);
        validate_local_asset_path(local_path, &["mp4", "mov", "mkv", "webm"], "scheduled video")?;

        if let Ok(r2) = R2Client::from_config(cfg) {
            let key = format!("_media/{}.mp4", job.id);
            r2.upload_media_file(local_path, &key).await?;
            job.r2_object_key = Some(key);
            job.remote_video_url = None;
        }
    }

    job.status = JobStatus::ScheduledQueue;
    job.updated_at = Utc::now();
    db.upsert_job(&job)?;

    // Reconcile & push full active queue to R2 if configured so GitHub Actions cron picks it up safely.
    if let Err(err) = sync_queue_with_r2_unlocked(db, cfg, &[]).await {
        // Avoid leaking orphaned media in R2 if queue push failed.
        cleanup_r2_if_any(cfg, &mut job).await;
        let _ = db.upsert_job(&job);
        return Err(err);
    }

    Ok(job)
}

/// Executes all due `ScheduledQueue` jobs.
/// When `remote_r2_queue` is true (GitHub Actions cron), reads and writes queue state directly
/// from the encrypted private Cloudflare R2 queue blob with zero files committed to git.
pub async fn run_due_queue(
    db: Option<&Database>,
    cfg: &AppConfig,
    remote_r2_queue: bool,
) -> Result<QueueRunSummary> {
    run_due_queue_with_options(db, cfg, remote_r2_queue, false).await
}

/// Executes all due `ScheduledQueue` jobs with optional fail-closed queue encryption enforcement.
pub async fn run_due_queue_with_options(
    db: Option<&Database>,
    cfg: &AppConfig,
    remote_r2_queue: bool,
    require_encryption: bool,
) -> Result<QueueRunSummary> {
    let _queue_guard = QUEUE_RUN_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let now = Utc::now();
    let mut notes = Vec::new();
    let mut published = 0usize;
    let mut failed = 0usize;

    let mut pre_sync_r2_failed = false;
    let mut remote_etag: Option<String> = None;
    let mut jobs = if remote_r2_queue {
        let r2 = R2Client::from_config_with_options(cfg, require_encryption)?;
        let (pulled, etag) = r2.pull_queue_with_etag().await?;
        remote_etag = etag;
        pulled
    } else if let Some(database) = db {
        // Reconcile with R2 first so jobs already published by CI cron are not double-published locally.
        if let Err(err) = sync_queue_with_r2_unlocked(database, cfg, &[]).await {
            pre_sync_r2_failed = true;
            notes.push(format!(
                "[WARN] Pre-run R2 sync failed (skipping R2-staged jobs locally to prevent duplicates): {}",
                sanitize_error_text(&err.to_string(), 200)
            ));
        }
        database.list_jobs(None)?
    } else {
        Vec::new()
    };

    let mut checked = 0usize;
    let mut mutated = false;

    for job in jobs.iter_mut() {
        if job.status != JobStatus::ScheduledQueue || job.scheduled_for > now {
            continue;
        }
        if validate_job_id(&job.id).is_err() {
            continue;
        }
        if pre_sync_r2_failed && job.r2_object_key.is_some() {
            continue;
        }
        // Defensively strip any stale native schedule timestamps because this queued job is due now.
        let min_future = now + chrono::Duration::minutes(10);
        match &mut job.payload {
            PlatformPayload::Youtube(ref mut yt)
                if yt.publish_at.map(|dt| dt <= min_future).unwrap_or(false) =>
            {
                yt.publish_at = None;
            }
            PlatformPayload::Facebook(ref mut fb)
                if fb
                    .scheduled_publish_time
                    .map(|dt| dt <= min_future)
                    .unwrap_or(false) =>
            {
                fb.scheduled_publish_time = None;
            }
            _ => {}
        }
        checked += 1;
        mutated = true;
        job.status = JobStatus::Publishing;
        job.attempts += 1;
        job.updated_at = Utc::now();
        if let Some(database) = db {
            let _ = database.upsert_job(job);
        }

        match execute_job_publish(cfg, job, remote_r2_queue).await {
            Ok(outcome) => {
                job.remote_post_id = Some(outcome.remote_post_id);
                let safe_url = sanitize_release_url(&outcome.release_url);
                job.release_url = safe_url.clone();
                job.status = if outcome.native_scheduled {
                    JobStatus::ScheduledNative
                } else {
                    JobStatus::Published
                };
                job.error_category = None;
                job.error_message = if outcome.notes.is_empty() {
                    None
                } else {
                    Some(sanitize_error_text(&outcome.notes.join(" | "), 400))
                };
                job.updated_at = Utc::now();
                cleanup_r2_if_any(cfg, job).await;
                record_attempt_safe(
                    db,
                    job,
                    Some(200),
                    None,
                    job.error_message.as_deref().unwrap_or("Published successfully."),
                    "ok",
                );
                published += 1;
                notes.push(format!(
                    "[OK] {} ({}) -> {}",
                    job.platform,
                    job.id,
                    safe_url.as_deref().unwrap_or("-")
                ));
            }
            Err(err) => {
                let (cat, http_code, safe_err) = classify_publish_error(&err);
                job.error_category = Some(cat);
                job.error_message = Some(safe_err.clone());
                job.status = if cat == PublishErrorCategory::NetworkAmbiguous {
                    // Never auto-retry ambiguous network failures to avoid duplicate posts.
                    JobStatus::NeedsReview
                } else if job.attempts >= 3
                    || matches!(
                        cat,
                        PublishErrorCategory::AuthExpired
                            | PublishErrorCategory::MediaInvalid
                            | PublishErrorCategory::PermissionDenied
                    )
                {
                    cleanup_r2_if_any(cfg, job).await;
                    JobStatus::Failed
                } else {
                    // Advance `scheduled_for` on rate-limit/quota retries so the next tick does
                    // not immediately re-hit the limit and exhaust all 3 attempts.
                    if cat == PublishErrorCategory::RateLimited {
                        job.scheduled_for = Utc::now() + chrono::Duration::minutes(15);
                    } else if cat == PublishErrorCategory::QuotaExceeded {
                        job.scheduled_for = Utc::now() + chrono::Duration::minutes(60);
                    }
                    JobStatus::ScheduledQueue
                };
                job.updated_at = Utc::now();
                record_attempt_safe(
                    db,
                    job,
                    http_code,
                    Some(cat),
                    &safe_err,
                    if job.status == JobStatus::NeedsReview {
                        "needs_review"
                    } else {
                        "failed"
                    },
                );
                if matches!(job.status, JobStatus::Failed | JobStatus::NeedsReview) {
                    send_failure_alert_webhook(cfg, job, cat, &safe_err).await;
                }
                failed += 1;
                notes.push(format!(
                    "[ERR:{}] {} ({}) attempt {}: {}",
                    cat.as_str(),
                    job.platform,
                    job.id,
                    job.attempts,
                    safe_err
                ));
            }
        }

        if let Some(database) = db {
            let _ = database.upsert_job(job);
        }
    }

    if mutated {
        if remote_r2_queue {
            let r2 = R2Client::from_config_with_options(cfg, require_encryption)?;
            let mut pushed = if remote_etag.is_some() {
                r2.push_queue_if_match(&jobs, remote_etag.as_deref()).await?
            } else {
                false
            };
            let mut current_jobs = jobs;
            for attempt in 0..5usize {
                if pushed {
                    break;
                }
                let (latest_remote, latest_etag) = r2.pull_queue_with_etag().await?;
                current_jobs = merge_job_lists(current_jobs, latest_remote, &[]);
                pushed = r2
                    .push_queue_if_match(&current_jobs, latest_etag.as_deref())
                    .await?;
                if !pushed {
                    tokio::time::sleep(std::time::Duration::from_millis(
                        75u64.saturating_mul((attempt as u64) + 1),
                    ))
                    .await;
                }
            }
            if !pushed {
                return Err(KanalCastError::Storage(
                    "Remote R2 queue push failed after repeated concurrent ETag conflicts.".into(),
                ));
            }
        } else if let Some(database) = db {
            let _ = sync_queue_with_r2_unlocked(database, cfg, &[]).await;
        }
    }

    Ok(QueueRunSummary {
        checked,
        published,
        failed,
        notes,
    })
}

/// Reschedules a queued, failed, or draft job to a new timestamp and syncs R2 queue cleanly.
pub async fn reschedule_job(
    db: &Database,
    cfg: &AppConfig,
    job_id: &str,
    new_scheduled_for: DateTime<Utc>,
) -> Result<ScheduledJob> {
    let _queue_guard = QUEUE_RUN_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let mut job = db
        .get_job(job_id)?
        .ok_or_else(|| KanalCastError::Validation(format!("Job '{job_id}' not found.")))?;

    if matches!(
        job.status,
        JobStatus::Published | JobStatus::Publishing | JobStatus::NeedsReview
    ) {
        return Err(KanalCastError::Validation(
            "Cannot reschedule a job that is published, currently publishing, or awaiting NeedsReview verification."
                .into(),
        ));
    }
    if job.status == JobStatus::ScheduledNative {
        return Err(KanalCastError::Validation(
            "Native-scheduled YouTube/Facebook jobs must be edited in YouTube Studio / Meta Business Suite."
                .into(),
        ));
    }

    // Clear embedded native schedule timestamps so when `run_due_queue` executes this
    // `ScheduledQueue` job at `now >= new_scheduled_for`, YouTube/Facebook publish cleanly instead
    // of rejecting a past `publishAt`/`scheduled_publish_time`.
    match &mut job.payload {
        PlatformPayload::Youtube(ref mut yt) => yt.publish_at = None,
        PlatformPayload::Facebook(ref mut fb) => fb.scheduled_publish_time = None,
        _ => {}
    }

    // If a previously failed job cleaned up its R2 object, re-stage from local media when R2 is configured.
    if job.r2_object_key.is_none() && payload_needs_video(&job.payload) {
        if let Some(ref local) = job.local_video_path {
            let local_path = Path::new(local);
            if local_video_ready(local_path).unwrap_or(false) {
                if let Ok(r2) = R2Client::from_config(cfg) {
                    validate_job_id(&job.id)?;
                    let key = format!("_media/{}.mp4", job.id);
                    r2.upload_media_file(local_path, &key).await?;
                    job.r2_object_key = Some(key);
                }
            }
        }
    }

    job.scheduled_for = new_scheduled_for;
    job.status = JobStatus::ScheduledQueue;
    job.attempts = 0;
    job.error_message = None;
    job.error_category = None;
    job.updated_at = Utc::now();
    db.upsert_job(&job)?;
    sync_queue_with_r2_unlocked(db, cfg, &[]).await?;
    Ok(job)
}

/// Immediately retries a failed, draft, cancelled, or queued job, updating SQLite and syncing R2 if configured.
pub async fn retry_job(db: &Database, cfg: &AppConfig, job_id: &str) -> Result<ScheduledJob> {
    let _queue_guard = QUEUE_RUN_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let mut job = db
        .get_job(job_id)?
        .ok_or_else(|| KanalCastError::Validation(format!("Job '{job_id}' not found.")))?;
    if matches!(
        job.status,
        JobStatus::Published
            | JobStatus::ScheduledNative
            | JobStatus::Publishing
            | JobStatus::NeedsReview
    ) {
        return Err(KanalCastError::Validation(
            "Only failed, draft, cancelled, or queued jobs can be retried (resolve NeedsReview jobs first)."
                .into(),
        ));
    }

    // Clear stale native schedule timestamps so immediate retry does not violate past-date API rules.
    let min_future = Utc::now() + chrono::Duration::minutes(10);
    match &mut job.payload {
        PlatformPayload::Youtube(ref mut yt)
            if yt.publish_at.map(|dt| dt <= min_future).unwrap_or(false) =>
        {
            yt.publish_at = None;
        }
        PlatformPayload::Facebook(ref mut fb)
            if fb
                .scheduled_publish_time
                .map(|dt| dt <= min_future)
                .unwrap_or(false) =>
        {
            fb.scheduled_publish_time = None;
        }
        _ => {}
    }

    job.status = JobStatus::Publishing;
    job.error_message = None;
    job.error_category = None;
    job.attempts += 1;
    job.updated_at = Utc::now();
    db.upsert_job(&job)?;

    match execute_job_publish(cfg, &mut job, false).await {
        Ok(outcome) => {
            job.remote_post_id = Some(outcome.remote_post_id);
            job.release_url = sanitize_release_url(&outcome.release_url);
            job.status = if outcome.native_scheduled {
                JobStatus::ScheduledNative
            } else {
                JobStatus::Published
            };
            job.error_category = None;
            if !outcome.notes.is_empty() {
                job.error_message = Some(sanitize_error_text(&outcome.notes.join(" | "), 400));
            }
            cleanup_r2_if_any(cfg, &mut job).await;
            job.updated_at = Utc::now();
            db.upsert_job(&job)?;
            record_attempt_safe(
                Some(db),
                &job,
                Some(200),
                None,
                job.error_message.as_deref().unwrap_or("Retry published successfully."),
                "ok",
            );
            let _ = sync_queue_with_r2_unlocked(db, cfg, &[]).await;
            Ok(job)
        }
        Err(err) => {
            let (cat, http_code, safe_err) = classify_publish_error(&err);
            job.status = if cat == PublishErrorCategory::NetworkAmbiguous {
                JobStatus::NeedsReview
            } else {
                JobStatus::Failed
            };
            job.error_category = Some(cat);
            job.error_message = Some(safe_err.clone());
            job.updated_at = Utc::now();
            db.upsert_job(&job)?;
            record_attempt_safe(
                Some(db),
                &job,
                http_code,
                Some(cat),
                &safe_err,
                if job.status == JobStatus::NeedsReview {
                    "needs_review"
                } else {
                    "failed"
                },
            );
            send_failure_alert_webhook(cfg, &job, cat, &safe_err).await;
            let _ = sync_queue_with_r2_unlocked(db, cfg, &[]).await;
            Err(err)
        }
    }
}

/// Cancels a non-terminal, non-publishing job, cleans up any staged R2 media, and reconciles R2.
pub async fn cancel_job(db: &Database, cfg: &AppConfig, job_id: &str) -> Result<ScheduledJob> {
    let _queue_guard = QUEUE_RUN_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let mut job = db
        .get_job(job_id)?
        .ok_or_else(|| KanalCastError::Validation(format!("Job '{job_id}' not found.")))?;
    if matches!(
        job.status,
        JobStatus::Published | JobStatus::ScheduledNative | JobStatus::Publishing
    ) {
        return Err(KanalCastError::Validation(
            "Cannot cancel a job that is already published, scheduled natively, or currently publishing."
                .into(),
        ));
    }
    job.status = JobStatus::Cancelled;
    job.updated_at = Utc::now();
    cleanup_r2_if_any(cfg, &mut job).await;
    db.upsert_job(&job)?;
    sync_queue_with_r2_unlocked(db, cfg, &[]).await?;
    Ok(job)
}

/// Deletes a non-publishing job from SQLite and remote R2 queue, cleaning up any staged R2 media.
pub async fn delete_job(db: &Database, cfg: &AppConfig, job_id: &str) -> Result<()> {
    let _queue_guard = QUEUE_RUN_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    if let Some(mut job) = db.get_job(job_id)? {
        if job.status == JobStatus::Publishing {
            return Err(KanalCastError::Validation(
                "Cannot delete a job while it is actively publishing.".into(),
            ));
        }
        if job.status == JobStatus::NeedsReview {
            return Err(KanalCastError::Validation(
                "Resolve or cancel this Needs Review job before deleting it so duplicate-post protection is preserved.".into(),
            ));
        }
        cleanup_r2_if_any(cfg, &mut job).await;
    }
    db.delete_job(job_id)?;
    sync_queue_with_r2_unlocked(db, cfg, &[job_id]).await?;
    Ok(())
}

/// Resolves a `NeedsReview` job after the user inspects the target platform:
/// either confirms it is already live (`Published`) or marks it `Failed` so it can be retried.
pub async fn resolve_needs_review_job(
    db: &Database,
    cfg: &AppConfig,
    job_id: &str,
    mark_published: bool,
    release_url: Option<String>,
) -> Result<ScheduledJob> {
    let _queue_guard = QUEUE_RUN_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let mut job = db
        .get_job(job_id)?
        .ok_or_else(|| KanalCastError::Validation(format!("Job '{job_id}' not found.")))?;
    if job.status != JobStatus::NeedsReview {
        return Err(KanalCastError::Validation(
            "Only jobs in Needs Review status can be resolved here.".into(),
        ));
    }
    if mark_published {
        job.status = JobStatus::Published;
        job.error_message = None;
        job.error_category = None;
        if let Some(ref url) = release_url {
            let trimmed = url.trim();
            if !trimmed.is_empty() {
                let clean = sanitize_release_url(trimmed).ok_or_else(|| {
                    KanalCastError::Validation(
                        "Release URL must be a valid https:// link to the target platform.".into(),
                    )
                })?;
                job.release_url = Some(clean);
            }
        }
        cleanup_r2_if_any(cfg, &mut job).await;
        record_attempt_safe(
            Some(db),
            &job,
            None,
            None,
            "Verified as published on platform by user.",
            "ok",
        );
    } else {
        job.status = JobStatus::Failed;
        job.error_message = Some("Confirmed not published on platform; ready to retry.".into());
        record_attempt_safe(
            Some(db),
            &job,
            None,
            job.error_category,
            "Confirmed not live on platform by user; unlocked for retry.",
            "failed",
        );
    }
    job.updated_at = Utc::now();
    db.upsert_job(&job)?;
    sync_queue_with_r2_unlocked(db, cfg, &[]).await?;
    Ok(job)
}

async fn execute_job_publish(
    cfg: &AppConfig,
    job: &mut ScheduledJob,
    remote_r2_queue: bool,
) -> Result<PublishOutcome> {
    let mut payload = job.payload.clone();
    // In remote CI mode, never allow a remote queue entry to read arbitrary local disk paths.
    if remote_r2_queue {
        if let PlatformPayload::Youtube(ref mut yt) = payload {
            yt.thumbnail_path = None;
            yt.caption_srt_path = None;
        }
    } else if let PlatformPayload::Youtube(ref yt) = payload {
        if let Some(ref thumb) = yt.thumbnail_path {
            validate_local_asset_path(
                Path::new(thumb),
                &["jpg", "jpeg", "png", "webp"],
                "YouTube thumbnail",
            )?;
        }
        if let Some(ref srt) = yt.caption_srt_path {
            validate_local_asset_path(Path::new(srt), &["srt", "vtt"], "YouTube caption")?;
        }
    }

    match &payload {
        PlatformPayload::Youtube(yt_opts) => {
            let client = YoutubeClient::from_config(cfg)?;
            if !remote_r2_queue {
                if let Some(ref local) = job.local_video_path {
                    let p = Path::new(local);
                    if local_video_ready(p)? {
                        return client.upload_video(p, yt_opts).await;
                    }
                }
            }
            // Headless CI runner: stream from private R2 via SigV4 authenticated GET
            let tmp = download_r2_to_temp(cfg, job).await?;
            let _tmp_guard = crate::path_safety::TempFileGuard::new(tmp.clone());
            client.upload_video(&tmp, yt_opts).await
        }
        PlatformPayload::Instagram(ig_opts) => {
            let client = MetaClient::from_config(cfg)?;
            if !remote_r2_queue {
                if let Some(ref local) = job.local_video_path {
                    let p = Path::new(local);
                    if local_video_ready(p)? {
                        return client
                            .publish_instagram_reel(MediaSource::LocalFile(p), ig_opts)
                            .await;
                    }
                }
            }
            // Headless CI runner: stream from private R2 via SigV4 -> direct binary upload to rupload.facebook.com
            let tmp = download_r2_to_temp(cfg, job).await?;
            let _tmp_guard = crate::path_safety::TempFileGuard::new(tmp.clone());
            client
                .publish_instagram_reel(MediaSource::LocalFile(&tmp), ig_opts)
                .await
        }
        PlatformPayload::Facebook(fb_opts) => {
            let client = MetaClient::from_config(cfg)?;
            if !remote_r2_queue {
                if let Some(ref local) = job.local_video_path {
                    let p = Path::new(local);
                    if local_video_ready(p)? {
                        return client
                            .publish_facebook_video(MediaSource::LocalFile(p), fb_opts)
                            .await;
                    }
                }
            }
            // Headless CI runner: stream from private R2 via SigV4 -> direct binary upload to Meta Graph
            let tmp = download_r2_to_temp(cfg, job).await?;
            let _tmp_guard = crate::path_safety::TempFileGuard::new(tmp.clone());
            client
                .publish_facebook_video(MediaSource::LocalFile(&tmp), fb_opts)
                .await
        }
        PlatformPayload::Tiktok(tt_opts) => {
            let client = TiktokClient::from_env_or_store()?;
            if !remote_r2_queue {
                if let Some(ref local) = job.local_video_path {
                    let p = Path::new(local);
                    if local_video_ready(p)? {
                        return client.upload_video_file(p, tt_opts).await;
                    }
                }
            }
            // Headless CI runner: stream from private R2 to temp file and upload in bounded 10 MiB chunks
            let tmp = download_r2_to_temp(cfg, job).await?;
            let _tmp_guard = crate::path_safety::TempFileGuard::new(tmp.clone());
            client.upload_video_file(&tmp, tt_opts).await
        }
        PlatformPayload::Threads(th_opts) => {
            let client = ThreadsClient::from_config(cfg)?;
            if th_opts.attach_video {
                // Threads API requires an HTTPS video_url: mint a fresh short-lived Presigned GET URL right at publish time.
                let presigned_url = ensure_r2_presigned_url(cfg, job, remote_r2_queue).await?;
                client.publish_post(Some(&presigned_url), th_opts).await
            } else {
                client.publish_post(None, th_opts).await
            }
        }
    }
}

async fn ensure_r2_presigned_url(
    cfg: &AppConfig,
    job: &mut ScheduledJob,
    remote_r2_queue: bool,
) -> Result<String> {
    let r2 = R2Client::from_config(cfg)?;
    let key = if let Some(ref existing) = job.r2_object_key {
        validate_r2_media_key(existing)?;
        existing.clone()
    } else if remote_r2_queue {
        return Err(KanalCastError::Storage(
            "Remote Threads video job is missing a staged R2 media object key.".into(),
        ));
    } else {
        let local = job.local_video_path.as_deref().ok_or_else(|| {
            KanalCastError::Validation("No local or R2 video object available for this job.".into())
        })?;
        let local_path = Path::new(local);
        validate_local_asset_path(local_path, &["mp4", "mov", "mkv", "webm"], "Threads video")?;
        validate_job_id(&job.id)?;
        let new_key = format!("_media/{}.mp4", job.id);
        r2.upload_media_file(local_path, &new_key).await?;
        job.r2_object_key = Some(new_key.clone());
        new_key
    };
    Ok(r2.presign_get_url(&key, DEFAULT_PRESIGN_EXPIRES_SECS, Some("video/mp4")))
}

async fn download_r2_to_temp(cfg: &AppConfig, job: &ScheduledJob) -> Result<std::path::PathBuf> {
    let key = job.r2_object_key.as_deref().ok_or_else(|| {
        KanalCastError::Storage("No staged R2 object key found for headless upload.".into())
    })?;
    validate_r2_media_key(key)?;
    let r2 = R2Client::from_config(cfg)?;
    // Always generate a fresh random UUID filename inside `%TEMP%/kanalcast` (never interpolate job.id).
    let tmp = kanalcast_temp_dir().join(format!("kanalcast_{}.mp4", Uuid::new_v4()));
    r2.download_to_file(key, &tmp).await?;
    Ok(tmp)
}

async fn cleanup_r2_if_any(cfg: &AppConfig, job: &mut ScheduledJob) {
    if let Some(key) = job.r2_object_key.take() {
        if validate_r2_media_key(&key).is_ok() {
            if let Ok(r2) = R2Client::from_config(cfg) {
                let _ = r2.delete_object(&key).await;
            }
        }
        job.remote_video_url = None;
    }
}

/// Syncs analytics concurrently across all configured platforms, stores snapshots in local SQLite (if given),
/// and optionally mirrors encrypted snapshots to Cloudflare R2 for cross-device / CI parity.
pub async fn sync_all_analytics(
    db: Option<&Database>,
    cfg: &AppConfig,
    push_r2: bool,
) -> Result<AnalyticsSyncSummary> {
    sync_all_analytics_with_options(db, cfg, push_r2, false).await
}

pub async fn sync_all_analytics_with_options(
    db: Option<&Database>,
    cfg: &AppConfig,
    push_r2: bool,
    require_encryption: bool,
) -> Result<AnalyticsSyncSummary> {
    if push_r2 && require_encryption {
        // Fail closed upfront in CI before running network calls if KANALCAST_QUEUE_KEY is missing.
        let _ = R2Client::from_config_with_options(cfg, true)?;
    }
    let need_local_insights = db.is_some();
    let yt_fut = async {
        match YoutubeClient::from_config(cfg) {
            Ok(yt) => {
                let region = if cfg.trend_default_region.trim().is_empty() {
                    "ID"
                } else {
                    cfg.trend_default_region.trim()
                };
                let (sync_res, trend_res) = if need_local_insights {
                    let (s, t) = tokio::join!(
                        yt.sync_analytics(20),
                        yt.fetch_trending_videos(region, None, 30)
                    );
                    (s, Some(t))
                } else {
                    (yt.sync_analytics(20).await, None)
                };
                let sync_tuple = match sync_res {
                    Ok(snaps) => (Platform::Youtube.as_str().to_string(), snaps, None),
                    Err(e) => (Platform::Youtube.as_str().to_string(), Vec::new(), Some(e.to_string())),
                };
                let pulse = trend_res
                    .and_then(|r| r.ok())
                    .filter(|v| !v.is_empty())
                    .map(|videos| {
                    YoutubeTrendingPulse {
                        region_code: region.to_uppercase(),
                        fetched_at: Utc::now(),
                        samples: videos
                            .into_iter()
                            .map(|v| YoutubeTrendingSample {
                                published_at: v.published_at,
                                views_per_hour: v.views_per_hour,
                            })
                            .collect(),
                    }
                });
                (sync_tuple, pulse)
            }
            Err(e) => (
                (Platform::Youtube.as_str().to_string(), Vec::new(), Some(e.to_string())),
                None,
            ),
        }
    };

    let meta_fut = async {
        match MetaClient::from_config(cfg) {
            Ok(meta) => {
                let (ig_res, fb_res, ig_online_res) = if need_local_insights {
                    let (i, f, o) = tokio::join!(
                        meta.sync_instagram_analytics(20),
                        meta.sync_facebook_analytics(20),
                        meta.fetch_instagram_online_followers()
                    );
                    (i, f, Some(o))
                } else {
                    let (i, f) = tokio::join!(
                        meta.sync_instagram_analytics(20),
                        meta.sync_facebook_analytics(20)
                    );
                    (i, f, None)
                };
                let ig = match ig_res {
                    Ok(snaps) => (Platform::Instagram.as_str().to_string(), snaps, None),
                    Err(e) => (Platform::Instagram.as_str().to_string(), Vec::new(), Some(e.to_string())),
                };
                let fb = match fb_res {
                    Ok(snaps) => (Platform::Facebook.as_str().to_string(), snaps, None),
                    Err(e) => (Platform::Facebook.as_str().to_string(), Vec::new(), Some(e.to_string())),
                };
                let ig_online = ig_online_res
                    .and_then(|r| r.ok())
                    .filter(|v| v.len() == 24);
                (ig, fb, ig_online)
            }
            Err(e) => {
                let msg = e.to_string();
                (
                    (Platform::Instagram.as_str().to_string(), Vec::new(), Some(msg.clone())),
                    (Platform::Facebook.as_str().to_string(), Vec::new(), Some(msg)),
                    None,
                )
            }
        }
    };

    let tt_fut = async {
        match TiktokClient::from_env_or_store() {
            Ok(tt) => match tt.sync_analytics(20).await {
                Ok(snaps) => (Platform::Tiktok.as_str().to_string(), snaps, None),
                Err(e) => (Platform::Tiktok.as_str().to_string(), Vec::new(), Some(e.to_string())),
            },
            Err(e) => (Platform::Tiktok.as_str().to_string(), Vec::new(), Some(e.to_string())),
        }
    };

    let th_fut = async {
        match ThreadsClient::from_config(cfg) {
            Ok(th) => match th.sync_analytics(20).await {
                Ok(snaps) => (Platform::Threads.as_str().to_string(), snaps, None),
                Err(e) => (Platform::Threads.as_str().to_string(), Vec::new(), Some(e.to_string())),
            },
            Err(e) => (Platform::Threads.as_str().to_string(), Vec::new(), Some(e.to_string())),
        }
    };

    let ((yt_res, yt_pulse), (ig_res, fb_res, ig_online), tt_res, th_res) =
        tokio::join!(yt_fut, meta_fut, tt_fut, th_fut);

    let mut all_snaps: Vec<VideoMetricSnapshot> = Vec::new();
    let mut per_platform = Vec::with_capacity(5);
    for (plat, snaps, err) in [yt_res, ig_res, fb_res, tt_res, th_res] {
        per_platform.push((
            plat,
            snaps.len(),
            err.map(|e| sanitize_error_text(&e, 280)),
        ));
        all_snaps.extend(snaps);
    }

    if let Some(database) = db {
        database.upsert_metrics_batch(&all_snaps)?;
        if let Some(online_hours) = ig_online {
            if let Ok(json) = serde_json::to_string(&online_hours) {
                let _ = database.upsert_insight_cache("instagram_online_followers", &json);
            }
        }
        if let Some(pulse) = yt_pulse {
            if let Ok(json) = serde_json::to_string(&pulse) {
                let _ = database.upsert_insight_cache("youtube_trending_pulse", &json);
            }
        }
    }

    if push_r2 && !all_snaps.is_empty() {
        let r2_opt = if require_encryption {
            Some(R2Client::from_config_with_options(cfg, true)?)
        } else {
            R2Client::from_config(cfg).ok()
        };
        if let Some(r2) = r2_opt {
            let mut merged_map: HashMap<String, VideoMetricSnapshot> = HashMap::new();
            for snap in r2.pull_analytics().await.unwrap_or_default() {
                merged_map.insert(snap.id.clone(), snap);
            }
            for snap in &all_snaps {
                merged_map.insert(snap.id.clone(), snap.clone());
            }
            let mut merged: Vec<VideoMetricSnapshot> = merged_map.into_values().collect();
            merged.sort_by_key(|s| std::cmp::Reverse(s.captured_at));
            merged.truncate(500);
            r2.push_analytics(&merged).await?;
        }
    }

    Ok(AnalyticsSyncSummary {
        synced_count: all_snaps.len(),
        per_platform,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ThreadsOptions;

    #[test]
    fn merge_job_lists_preserves_terminal_remote_status() {
        let now = Utc::now();
        let make = |status: JobStatus, updated_offset_secs: i64| ScheduledJob {
            id: "j1".into(),
            project_id: None,
            profile_id: "default".into(),
            platform: Platform::Threads,
            status,
            scheduled_for: now,
            local_video_path: None,
            r2_object_key: None,
            remote_video_url: None,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: "Halo".into(),
                attach_video: false,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: vec![],
                is_made_with_ai: false,
            }),
            remote_post_id: None,
            release_url: None,
            error_message: None,
            error_category: None,
            idempotency_key: None,
            attempts: 0,
            created_at: now,
            updated_at: now + chrono::Duration::seconds(updated_offset_secs),
        };

        let local = vec![make(JobStatus::ScheduledQueue, 10)];
        let remote = vec![make(JobStatus::Published, 5)];
        let merged = merge_job_lists(local, remote, &[]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].status, JobStatus::Published);

        let after_delete = merge_job_lists(vec![make(JobStatus::Failed, 0)], vec![make(JobStatus::Failed, 0)], &["j1"]);
        assert!(after_delete.is_empty());
    }

    #[test]
    fn r2_media_key_and_release_url_validators_block_abuse() {
        assert!(validate_r2_media_key("_media/job_1-clip.mp4").is_ok());
        assert!(validate_r2_media_key("_kanalcast/queue.bin").is_err());
        assert!(validate_r2_media_key("_media/../_kanalcast/queue.bin").is_err());
        assert!(validate_r2_media_key("_media/nested/clip.mp4").is_err());

        assert_eq!(
            sanitize_release_url("https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("https://youtu.be/dQw4w9WgXcQ")
        );
        assert_eq!(sanitize_release_url("javascript:alert(1)"), None);
        assert_eq!(sanitize_release_url("file:///C:/Windows/win.ini"), None);
    }

    #[test]
    fn merge_job_lists_allows_reschedule_from_failed_to_scheduled_queue() {
        let now = Utc::now();
        let make = |status: JobStatus, updated_offset_secs: i64| ScheduledJob {
            id: "j_resched".into(),
            project_id: None,
            profile_id: "default".into(),
            platform: Platform::Threads,
            status,
            scheduled_for: now,
            local_video_path: None,
            r2_object_key: None,
            remote_video_url: None,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: "Halo".into(),
                attach_video: false,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: vec![],
                is_made_with_ai: false,
            }),
            remote_post_id: None,
            release_url: None,
            error_message: None,
            error_category: None,
            idempotency_key: None,
            attempts: 0,
            created_at: now,
            updated_at: now + chrono::Duration::seconds(updated_offset_secs),
        };

        let local_rescheduled = vec![make(JobStatus::ScheduledQueue, 20)];
        let remote_older_failed = vec![make(JobStatus::Failed, 5)];
        let merged = merge_job_lists(local_rescheduled, remote_older_failed, &[]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].status, JobStatus::ScheduledQueue);
    }

    #[test]
    fn recover_stuck_publishing_jobs_marks_interrupted_jobs_needs_review() {
        let tmp_db = kanalcast_temp_dir().join(format!("test_recover_{}.db", Uuid::new_v4()));
        let db = Database::open(&tmp_db).expect("open temp db");
        let now = Utc::now();
        let stuck = ScheduledJob {
            id: "j_stuck".into(),
            project_id: None,
            profile_id: "default".into(),
            platform: Platform::Youtube,
            status: JobStatus::Publishing,
            scheduled_for: now,
            local_video_path: None,
            r2_object_key: None,
            remote_video_url: None,
            payload: PlatformPayload::Threads(ThreadsOptions {
                text: "Test".into(),
                attach_video: false,
                topic_tag: None,
                reply_control: "everyone".into(),
                extra_posts: vec![],
                is_made_with_ai: false,
            }),
            remote_post_id: None,
            release_url: None,
            error_message: None,
            error_category: None,
            idempotency_key: Some("idem-stuck".into()),
            attempts: 1,
            created_at: now,
            updated_at: now,
        };
        db.upsert_job(&stuck).expect("upsert stuck");
        let count = recover_stuck_publishing_jobs(&db);
        assert_eq!(count, 1);
        let reloaded = db.get_job("j_stuck").expect("get").expect("present");
        assert_eq!(reloaded.status, JobStatus::NeedsReview);
        assert_eq!(reloaded.error_category, Some(PublishErrorCategory::NetworkAmbiguous));
        assert!(reloaded.error_message.unwrap_or_default().contains("Interrupted"));
        assert_eq!(db.list_job_attempts("j_stuck").unwrap().len(), 1);
        let _ = std::fs::remove_file(&tmp_db);
    }

    #[test]
    fn classify_publish_error_maps_auth_rate_quota_and_network() {
        let auth_err = KanalCastError::PlatformApi {
            platform: "meta".into(),
            message: "Error validating access token (401) sub:463".into(),
        };
        assert_eq!(classify_publish_error(&auth_err).0, PublishErrorCategory::AuthExpired);
        assert_eq!(classify_publish_error(&auth_err).1, Some(401));

        let rate_err = KanalCastError::PlatformApi {
            platform: "tiktok".into(),
            message: "Request failed (429): spam_risk_too_many_posts".into(),
        };
        assert_eq!(classify_publish_error(&rate_err).0, PublishErrorCategory::RateLimited);
        assert_eq!(classify_publish_error(&rate_err).1, Some(429));

        let quota_err = KanalCastError::PlatformApi {
            platform: "youtube".into(),
            message: "403/quotaExceeded daily limit".into(),
        };
        assert_eq!(classify_publish_error(&quota_err).0, PublishErrorCategory::QuotaExceeded);
    }

    #[test]
    fn merge_job_lists_strips_untrusted_local_paths_from_remote_jobs() {
        let now = Utc::now();
        let remote_job = ScheduledJob {
            id: "j_remote_evil".into(),
            project_id: None,
            profile_id: "default".into(),
            platform: Platform::Youtube,
            status: JobStatus::ScheduledQueue,
            scheduled_for: now,
            local_video_path: Some(r"C:\Users\victim\secret.mp4".into()),
            r2_object_key: Some("_media/j_remote_evil.mp4".into()),
            remote_video_url: None,
            payload: PlatformPayload::Youtube(crate::models::YoutubeOptions {
                title: "Remote".into(),
                description: String::new(),
                tags: vec![],
                category_id: "27".into(),
                default_language: "id".into(),
                privacy_status: "private".into(),
                made_for_kids: false,
                contains_synthetic_media: false,
                thumbnail_path: Some(r"\\attacker\share\thumb.jpg".into()),
                caption_srt_path: Some(r"/\attacker\share\sub.srt".into()),
                playlist_id: None,
                publish_at: None,
                is_short: false,
                related_video_id: None,
                first_comment: None,
            }),
            remote_post_id: None,
            release_url: None,
            error_message: None,
            error_category: None,
            idempotency_key: None,
            attempts: 0,
            created_at: now,
            updated_at: now,
        };
        let merged = merge_job_lists(vec![], vec![remote_job], &[]);
        assert_eq!(merged.len(), 1);
        assert!(merged[0].local_video_path.is_none());
        if let PlatformPayload::Youtube(ref yt) = merged[0].payload {
            assert!(yt.thumbnail_path.is_none());
            assert!(yt.caption_srt_path.is_none());
        } else {
            panic!("expected youtube payload");
        }
    }

    #[test]
    fn reject_unsafe_asset_syntax_blocks_mixed_slash_unc_and_ads() {
        assert!(reject_unsafe_asset_syntax(Path::new(r"/\attacker\share\v.mp4"), "video").is_err());
        assert!(reject_unsafe_asset_syntax(Path::new(r"\/attacker/share/v.mp4"), "video").is_err());
        assert!(reject_unsafe_asset_syntax(Path::new("evil.exe:fake.mp4"), "video").is_err());
        assert!(reject_unsafe_asset_syntax(Path::new("../v.mp4"), "video").is_err());
        assert!(reject_unsafe_asset_syntax(Path::new(r"C:\Videos\clip.mp4"), "video").is_ok());
    }

    #[test]
    fn classify_publish_error_distinguishes_auth_config_and_meta_codes() {
        assert_eq!(
            classify_publish_error(&KanalCastError::Auth {
                platform: "youtube".into(),
                message: "token expired".into(),
            })
            .0,
            PublishErrorCategory::AuthExpired
        );
        assert_eq!(
            classify_publish_error(&KanalCastError::Config("missing page id".into())).0,
            PublishErrorCategory::PermissionDenied
        );
        let meta_190 = KanalCastError::PlatformApi {
            platform: "meta".into(),
            message: "[190/sub:463] Session has expired".into(),
        };
        assert_eq!(
            classify_publish_error(&meta_190).0,
            PublishErrorCategory::AuthExpired
        );
        let meta_rate = KanalCastError::PlatformApi {
            platform: "meta".into(),
            message: "[4/sub:0] Application request limit reached".into(),
        };
        assert_eq!(
            classify_publish_error(&meta_rate).0,
            PublishErrorCategory::RateLimited
        );
    }

    #[tokio::test]
    async fn scheduler_guards_needs_review_publishing_and_clears_native_timestamps() {
        let db = Database::open_in_memory().unwrap();
        let cfg = AppConfig::default();
        let now = Utc::now();

        let mk_job = |id: &str, status: JobStatus| ScheduledJob {
            id: id.into(),
            project_id: None,
            profile_id: "default".into(),
            platform: Platform::Youtube,
            status,
            scheduled_for: now + chrono::Duration::hours(1),
            local_video_path: None,
            r2_object_key: None,
            remote_video_url: None,
            payload: PlatformPayload::Youtube(crate::models::YoutubeOptions {
                title: "Guard Test".into(),
                description: "Desc".into(),
                tags: vec![],
                category_id: "27".into(),
                default_language: "id".into(),
                privacy_status: "private".into(),
                made_for_kids: false,
                contains_synthetic_media: false,
                thumbnail_path: None,
                caption_srt_path: None,
                playlist_id: None,
                publish_at: Some(now + chrono::Duration::hours(1)),
                is_short: false,
                related_video_id: None,
                first_comment: None,
            }),
            remote_post_id: None,
            release_url: None,
            error_message: None,
            error_category: None,
            idempotency_key: None,
            attempts: 1,
            created_at: now,
            updated_at: now,
        };

        db.upsert_job(&mk_job("j_review", JobStatus::NeedsReview)).unwrap();
        db.upsert_job(&mk_job("j_pub", JobStatus::Publishing)).unwrap();
        db.upsert_job(&mk_job("j_fail", JobStatus::Failed)).unwrap();

        // NeedsReview cannot be retried, rescheduled, or deleted until explicitly resolved.
        assert!(retry_job(&db, &cfg, "j_review").await.is_err());
        assert!(
            reschedule_job(&db, &cfg, "j_review", now + chrono::Duration::hours(3))
                .await
                .is_err()
        );
        assert!(delete_job(&db, &cfg, "j_review").await.is_err());
        // Resolving NeedsReview as published rejects malformed non-HTTPS release URLs.
        assert!(
            resolve_needs_review_job(
                &db,
                &cfg,
                "j_review",
                true,
                Some("javascript:alert(1)".to_string()),
            )
            .await
            .is_err()
        );

        // merge_job_lists must keep NeedsReview sticky over a newer ScheduledQueue update.
        let mut review_job = mk_job("j_sticky", JobStatus::NeedsReview);
        review_job.updated_at = now;
        let mut stale_queue = mk_job("j_sticky", JobStatus::ScheduledQueue);
        stale_queue.updated_at = now + chrono::Duration::seconds(30);
        let merged = merge_job_lists(vec![review_job], vec![stale_queue], &[]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].status, JobStatus::NeedsReview);

        // Actively Publishing job cannot be cancelled or deleted.
        assert!(cancel_job(&db, &cfg, "j_pub").await.is_err());
        assert!(delete_job(&db, &cfg, "j_pub").await.is_err());

        // Rescheduling a Failed YouTube job clears embedded native publish_at.
        let moved = reschedule_job(&db, &cfg, "j_fail", now + chrono::Duration::hours(4))
            .await
            .unwrap();
        assert_eq!(moved.status, JobStatus::ScheduledQueue);
        if let PlatformPayload::Youtube(ref yt) = moved.payload {
            assert!(yt.publish_at.is_none());
        } else {
            panic!("expected youtube payload");
        }
    }
}
