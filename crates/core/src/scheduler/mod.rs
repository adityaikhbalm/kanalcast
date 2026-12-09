mod analytics_sync;
mod policy;
mod r2_sync;

pub use analytics_sync::{sync_all_analytics, sync_all_analytics_with_options};
pub use policy::{
    classify_publish_error, recover_stuck_publishing_jobs, recover_stuck_publishing_jobs_before,
    sanitize_release_url, validate_job_id, validate_r2_media_key,
};
pub use r2_sync::{merge_job_lists, sync_queue_with_r2};

use policy::{
    compute_idempotency_key, local_video_ready, payload_needs_video, record_attempt_safe,
    send_failure_alert_webhook, validate_local_asset_path,
};
use r2_sync::{
    cleanup_r2_if_any, download_r2_to_temp, ensure_r2_presigned_url, sync_queue_with_r2_unlocked,
};

use crate::config::AppConfig;
use crate::db::Database;
use crate::error::{KanalCastError, Result};
use crate::http::sanitize_error_text;
use crate::models::{JobStatus, PlatformPayload, PublishErrorCategory, PublishOutcome, ScheduledJob};
use crate::platforms::meta::{MediaSource, MetaClient};
use crate::platforms::threads::ThreadsClient;
use crate::platforms::tiktok::TiktokClient;
use crate::platforms::youtube::YoutubeClient;
use crate::storage::R2Client;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;
use uuid::Uuid;

pub(super) static QUEUE_RUN_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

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

        if let Ok(r2) = R2Client::from_config_async(cfg).await {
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
        // Roll back staged R2 media and the local SQLite row so a failed queue push never leaves
        // an orphaned `ScheduledQueue` job that poisons idempotency or publishes silently later.
        cleanup_r2_if_any(cfg, &mut job).await;
        let _ = db.delete_job(&job.id);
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
        let r2 = R2Client::from_config_with_options_async(cfg, require_encryption).await?;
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
            let r2 = R2Client::from_config_with_options_async(cfg, require_encryption).await?;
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

    let original_job = job.clone();

    // Clear embedded native schedule timestamps so when `run_due_queue` executes this
    // `ScheduledQueue` job at `now >= new_scheduled_for`, YouTube/Facebook publish cleanly instead
    // of rejecting a past `publishAt`/`scheduled_publish_time`.
    match &mut job.payload {
        PlatformPayload::Youtube(ref mut yt) => yt.publish_at = None,
        PlatformPayload::Facebook(ref mut fb) => fb.scheduled_publish_time = None,
        _ => {}
    }

    // If a previously failed job cleaned up its R2 object, re-stage from local media when R2 is configured.
    let mut staged_new_r2 = false;
    if job.r2_object_key.is_none() && payload_needs_video(&job.payload) {
        if let Some(ref local) = job.local_video_path {
            let local_path = Path::new(local);
            if local_video_ready(local_path).unwrap_or(false) {
                if let Ok(r2) = R2Client::from_config_async(cfg).await {
                    validate_job_id(&job.id)?;
                    let key = format!("_media/{}.mp4", job.id);
                    r2.upload_media_file(local_path, &key).await?;
                    job.r2_object_key = Some(key);
                    staged_new_r2 = true;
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
    if let Err(err) = sync_queue_with_r2_unlocked(db, cfg, &[]).await {
        if staged_new_r2 {
            cleanup_r2_if_any(cfg, &mut job).await;
        }
        let _ = db.upsert_job(&original_job);
        return Err(err);
    }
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

    let mut existing = db.get_job(job_id)?;
    if let Some(ref job) = existing {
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
    }
    // Push the deletion tombstone to R2 before deleting locally so a transient R2 error cannot
    // cause the next sync to resurrect a deleted job.
    sync_queue_with_r2_unlocked(db, cfg, &[job_id]).await?;
    if let Some(ref mut job) = existing {
        cleanup_r2_if_any(cfg, job).await;
    }
    db.delete_job(job_id)?;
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
            let client = YoutubeClient::from_config_async(cfg).await?;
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
            let client = MetaClient::from_config_async(cfg).await?;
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
            let client = MetaClient::from_config_async(cfg).await?;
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
            let client = TiktokClient::from_env_or_store_async().await?;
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
            let client = ThreadsClient::from_config_async(cfg).await?;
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


#[cfg(test)]
mod tests;
