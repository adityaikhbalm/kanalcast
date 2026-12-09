use super::policy::{
    is_terminal_status, sanitize_release_url, validate_job_id, validate_local_asset_path,
    validate_r2_media_key,
};
use super::QUEUE_RUN_LOCK;
use crate::config::AppConfig;
use crate::db::Database;
use crate::error::{KanalCastError, Result};
use crate::http::kanalcast_temp_dir;
use crate::models::{JobStatus, PlatformPayload, ScheduledJob};
use crate::storage::{R2Client, DEFAULT_PRESIGN_EXPIRES_SECS};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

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

pub(super) async fn sync_queue_with_r2_unlocked(
    db: &Database,
    cfg: &AppConfig,
    deleted_ids: &[&str],
) -> Result<()> {
    let Ok(r2) = R2Client::from_config_async(cfg).await else {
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


pub(super) async fn ensure_r2_presigned_url(
    cfg: &AppConfig,
    job: &mut ScheduledJob,
    remote_r2_queue: bool,
) -> Result<String> {
    let r2 = R2Client::from_config_async(cfg).await?;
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

pub(super) async fn download_r2_to_temp(cfg: &AppConfig, job: &ScheduledJob) -> Result<std::path::PathBuf> {
    let key = job.r2_object_key.as_deref().ok_or_else(|| {
        KanalCastError::Storage("No staged R2 object key found for headless upload.".into())
    })?;
    validate_r2_media_key(key)?;
    let r2 = R2Client::from_config_async(cfg).await?;
    // Always generate a fresh random UUID filename inside `%TEMP%/kanalcast` (never interpolate job.id).
    let tmp = kanalcast_temp_dir().join(format!("kanalcast_{}.mp4", Uuid::new_v4()));
    r2.download_to_file(key, &tmp).await?;
    Ok(tmp)
}

pub(super) async fn cleanup_r2_if_any(cfg: &AppConfig, job: &mut ScheduledJob) {
    if let Some(key) = job.r2_object_key.take() {
        if validate_r2_media_key(&key).is_ok() {
            if let Ok(r2) = R2Client::from_config_async(cfg).await {
                let _ = r2.delete_object(&key).await;
            }
        }
        job.remote_video_url = None;
    }
}
