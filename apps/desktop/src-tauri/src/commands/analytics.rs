use crate::security::{map_err, validate_local_ipc_path};
use crate::state::{DbState, ServicesState};
use chrono::{DateTime, Utc};
use kanalcast_core::config::AppConfig;
use kanalcast_core::domain::{Draft, ScheduleJobRequest};
use kanalcast_core::models::{
    AlgorithmReport, JobStatus, PlatformPayload, ScheduledJob, TrendRadarReport,
    YoutubeTrendingPulse, YoutubeTrendingSample,
};
use std::path::Path;
use kanalcast_core::scheduler::{
    reschedule_job, retry_job, run_due_queue, schedule_job, sync_all_analytics,
    sync_queue_with_r2, validate_r2_media_key, AnalyticsSyncSummary, QueueRunSummary,
    ScheduleRequest,
};
use kanalcast_core::storage::R2Client;
use kanalcast_core::trends::{analyze_trends_with_ai, fetch_trend_radar};

#[tauri::command]
pub async fn schedule_job_cmd(
    db_state: tauri::State<'_, DbState>,
    request: ScheduleRequest,
) -> Result<ScheduledJob, String> {
    let validated = ScheduleJobRequest::<Draft>::new(request)
        .validate()
        .map_err(map_err)?
        .into_inner();
    let video_to_check = validated.local_video_path.clone();
    let (thumb_to_check, srt_to_check) = match &validated.payload {
        PlatformPayload::Youtube(yt) => (yt.thumbnail_path.clone(), yt.caption_srt_path.clone()),
        _ => (None, None),
    };
    let cfg = tokio::task::spawn_blocking(move || {
        if !video_to_check.trim().is_empty() {
            validate_local_ipc_path(Path::new(video_to_check.trim()), "video", true)?;
        }
        if let Some(ref thumb) = thumb_to_check {
            if !thumb.trim().is_empty() {
                validate_local_ipc_path(Path::new(thumb.trim()), "YouTube thumbnail", true)?;
            }
        }
        if let Some(ref srt) = srt_to_check {
            if !srt.trim().is_empty() {
                validate_local_ipc_path(Path::new(srt.trim()), "YouTube caption", true)?;
            }
        }
        AppConfig::load().map_err(map_err)
    })
    .await
    .map_err(map_err)??;
    schedule_job(&db_state.0, &cfg, validated)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn list_jobs_cmd(
    services: tauri::State<'_, ServicesState>,
) -> Result<Vec<ScheduledJob>, String> {
    let svc = services.0.clone();
    tokio::task::spawn_blocking(move || svc.list_jobs().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn cancel_job_cmd(
    db_state: tauri::State<'_, DbState>,
    job_id: String,
) -> Result<ScheduledJob, String> {
    let db = db_state.0.clone();
    let job_id_load = job_id.clone();
    let (cfg, mut job) = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let job = db
            .get_job(&job_id_load)
            .map_err(map_err)?
            .ok_or_else(|| format!("Job '{job_id_load}' not found"))?;
        Ok::<(AppConfig, ScheduledJob), String>((cfg, job))
    })
    .await
    .map_err(map_err)??;

    if matches!(job.status, JobStatus::Published | JobStatus::ScheduledNative) {
        return Err(
            "Cannot cancel a job that is already published or scheduled natively on the platform."
                .into(),
        );
    }
    job.status = JobStatus::Cancelled;
    job.updated_at = Utc::now();

    if let Ok(r2) = R2Client::from_config(&cfg) {
        if let Some(key) = job.r2_object_key.take() {
            if validate_r2_media_key(&key).is_ok() {
                let _ = r2.delete_object(&key).await;
            }
            job.remote_video_url = None;
        }
    }
    let db_save = db_state.0.clone();
    let job_save = job.clone();
    tokio::task::spawn_blocking(move || db_save.upsert_job(&job_save).map_err(map_err))
        .await
        .map_err(map_err)??;
    sync_queue_with_r2(&db_state.0, &cfg, &[])
        .await
        .map_err(map_err)?;
    Ok(job)
}

#[tauri::command]
pub async fn retry_job_cmd(
    db_state: tauri::State<'_, DbState>,
    job_id: String,
) -> Result<ScheduledJob, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    retry_job(&db_state.0, &cfg, &job_id)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn delete_job_cmd(
    db_state: tauri::State<'_, DbState>,
    job_id: String,
) -> Result<(), String> {
    let db_load = db_state.0.clone();
    let job_id_load = job_id.clone();
    let (cfg, job_opt) = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let job_opt = db_load.get_job(&job_id_load).map_err(map_err)?;
        Ok::<(AppConfig, Option<ScheduledJob>), String>((cfg, job_opt))
    })
    .await
    .map_err(map_err)??;

    if let Some(job) = job_opt {
        if let Some(key) = job.r2_object_key {
            if validate_r2_media_key(&key).is_ok() {
                if let Ok(r2) = R2Client::from_config(&cfg) {
                    let _ = r2.delete_object(&key).await;
                }
            }
        }
    }
    let db_del = db_state.0.clone();
    let job_id_del = job_id.clone();
    tokio::task::spawn_blocking(move || db_del.delete_job(&job_id_del).map_err(map_err))
        .await
        .map_err(map_err)??;
    sync_queue_with_r2(&db_state.0, &cfg, &[job_id.as_str()])
        .await
        .map_err(map_err)?;
    Ok(())
}

#[tauri::command]
pub async fn run_queue_now_cmd(
    db_state: tauri::State<'_, DbState>,
) -> Result<QueueRunSummary, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    run_due_queue(Some(&db_state.0), &cfg, false)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn sync_analytics_cmd(
    db_state: tauri::State<'_, DbState>,
) -> Result<AnalyticsSyncSummary, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    // Also merge CI-synced metrics from R2 if configured
    if let Ok(r2) = R2Client::from_config(&cfg) {
        if let Ok(remote_snaps) = r2.pull_analytics().await {
            if !remote_snaps.is_empty() {
                let db = db_state.0.clone();
                let _ = tokio::task::spawn_blocking(move || db.upsert_metrics_batch(&remote_snaps))
                    .await;
            }
        }
    }
    sync_all_analytics(Some(&db_state.0), &cfg, true)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn reschedule_job_cmd(
    db_state: tauri::State<'_, DbState>,
    job_id: String,
    scheduled_for: String,
) -> Result<ScheduledJob, String> {
    let dt = DateTime::parse_from_rfc3339(&scheduled_for)
        .map_err(map_err)?
        .with_timezone(&Utc);
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    reschedule_job(&db_state.0, &cfg, &job_id, dt)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn fetch_trend_radar_cmd(
    db_state: tauri::State<'_, DbState>,
    region_code: Option<String>,
    category_id: Option<String>,
    max_results: Option<usize>,
) -> Result<TrendRadarReport, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let region = region_code
        .filter(|r| !r.trim().is_empty())
        .unwrap_or_else(|| cfg.trend_default_region.clone());
    let report = fetch_trend_radar(&cfg, &region, category_id.as_deref(), max_results.unwrap_or(30))
        .await
        .map_err(map_err)?;

    if !report.videos.is_empty() {
        let pulse = YoutubeTrendingPulse {
            region_code: report.region_code.clone(),
            fetched_at: report.fetched_at,
            samples: report
                .videos
                .iter()
                .map(|v| YoutubeTrendingSample {
                    published_at: v.published_at,
                    views_per_hour: v.views_per_hour,
                })
                .collect(),
        };
        if let Ok(json) = serde_json::to_string(&pulse) {
            let db = db_state.0.clone();
            let _ = tokio::task::spawn_blocking(move || {
                db.upsert_insight_cache("youtube_trending_pulse", &json)
            })
            .await;
        }
    }

    Ok(report)
}

#[tauri::command]
pub async fn analyze_trends_ai_cmd(report: TrendRadarReport) -> Result<String, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    analyze_trends_with_ai(&report, &cfg).await.map_err(map_err)
}

#[tauri::command]
pub async fn get_algorithm_report_cmd(
    services: tauri::State<'_, ServicesState>,
) -> Result<AlgorithmReport, String> {
    let svc = services.0.clone();
    tokio::task::spawn_blocking(move || svc.build_algorithm_report().map_err(map_err))
        .await
        .map_err(map_err)?
}
