use crate::args::PublishArgs;
use crate::payload::{build_schedule_request, validate_publish_paths};
use anyhow::Result;
use kanalcast_core::config::{db_path, AppConfig};
use kanalcast_core::db::Database;
use kanalcast_core::media::{validate_for_platform, MediaEngine};
use kanalcast_core::models::{JobStatus, Platform, PreflightStatus};
use kanalcast_core::preflight::run_publishing_preflight;
use kanalcast_core::scheduler::{
    cancel_job, recover_stuck_publishing_jobs, resolve_needs_review_job, retry_job,
    run_due_queue_with_options, schedule_job,
};
use kanalcast_core::storage::R2Client;
use std::process::ExitCode;

/// Determines the CLI exit code for an immediate or queued `schedule` result.
pub fn exit_code_for_job_status(status: JobStatus) -> ExitCode {
    match status {
        JobStatus::Failed | JobStatus::NeedsReview => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

pub async fn cmd_schedule(cfg: &AppConfig, args: PublishArgs) -> Result<ExitCode> {
    validate_publish_paths(&args)?;
    let plat: Platform = args
        .platform
        .parse()
        .map_err(|e: String| anyhow::anyhow!(e))?;
    let attach_threads_video =
        matches!(plat, Platform::Threads) && !args.text_only && args.video.is_some();
    let needs_video = !matches!(plat, Platform::Threads) || attach_threads_video;

    let probe = if needs_video {
        let video_path = args.video.clone().ok_or_else(|| {
            anyhow::anyhow!(
                "--video <PATH> is required for {} (omit only for `--platform threads --text-only`).",
                plat.display_name()
            )
        })?;
        let cfg_bg = cfg.clone();
        let p = tokio::task::spawn_blocking(move || {
            let media = MediaEngine::from_config(&cfg_bg);
            media.probe(&video_path)
        })
        .await??;
        let warnings = validate_for_platform(&p, plat);
        for w in &warnings {
            eprintln!("[WARN] {w}");
        }
        Some(p)
    } else {
        None
    };

    let (_, _, req) = build_schedule_request(&args, cfg, probe.as_ref())?;
    let db = tokio::task::spawn_blocking(|| -> Result<_> { Ok(Database::open(&db_path()?)?) })
        .await??;
    let job = schedule_job(&db, cfg, req).await?;
    println!("{}", serde_json::to_string_pretty(&job)?);
    Ok(exit_code_for_job_status(job.status))
}

pub async fn cmd_preflight(cfg: &AppConfig, args: PublishArgs) -> Result<ExitCode> {
    validate_publish_paths(&args)?;
    let probe = if let Some(video_path) = args.video.clone() {
        let cfg_bg = cfg.clone();
        match tokio::task::spawn_blocking(move || {
            let media = MediaEngine::from_config(&cfg_bg);
            media.probe(&video_path)
        })
        .await?
        {
            Ok(p) => Some(p),
            Err(err) => {
                eprintln!("[WARN] Failed to probe video before preflight: {err}");
                None
            }
        }
    } else {
        None
    };

    let (_, _, req) = build_schedule_request(&args, cfg, probe.as_ref())?;
    let cfg_bg = cfg.clone();
    let report = tokio::task::spawn_blocking(move || -> Result<_> {
        let db = Database::open(&db_path()?)?;
        Ok(run_publishing_preflight(
            &req,
            &cfg_bg,
            &db,
            None,
            probe.as_ref(),
        ))
    })
    .await??;

    println!("{}", serde_json::to_string_pretty(&report)?);
    if report.overall_status == PreflightStatus::Blocked {
        Ok(ExitCode::FAILURE)
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

pub async fn cmd_run_queue(
    cfg: &AppConfig,
    remote: bool,
    require_encryption: bool,
) -> Result<ExitCode> {
    let db = if remote {
        None
    } else {
        let (opened, recovered) = tokio::task::spawn_blocking(|| -> Result<_> {
            let opened = Database::open(&db_path()?)?;
            let recovered = recover_stuck_publishing_jobs(&opened);
            Ok((opened, recovered))
        })
        .await??;
        if recovered > 0 {
            eprintln!(
                "[WARN] Moved {recovered} interrupted Publishing job(s) to NeedsReview."
            );
        }
        Some(opened)
    };
    let summary =
        run_due_queue_with_options(db.as_ref(), cfg, remote, require_encryption).await?;
    println!("{}", serde_json::to_string_pretty(&summary)?);
    if summary.failed > 0 {
        Ok(ExitCode::FAILURE)
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

pub async fn cmd_queue(
    cfg: &AppConfig,
    remote: bool,
    require_encryption: bool,
) -> Result<ExitCode> {
    let jobs = if remote {
        R2Client::from_config_with_options_async(cfg, require_encryption)
            .await?
            .pull_queue()
            .await?
    } else {
        tokio::task::spawn_blocking(|| -> Result<_> {
            let db = Database::open(&db_path()?)?;
            Ok(db.list_jobs(None)?)
        })
        .await??
    };
    for j in &jobs {
        let short_id: String = j.id.chars().take(8).collect();
        println!(
            "{} | {:<10} | {:<16} | {} | {}",
            short_id,
            j.platform.as_str(),
            j.status.as_str(),
            j.scheduled_for.to_rfc3339(),
            j.release_url
                .as_deref()
                .or(j.error_message.as_deref())
                .unwrap_or("-")
        );
    }
    if jobs.is_empty() {
        println!("Queue is empty.");
    }
    Ok(ExitCode::SUCCESS)
}

pub async fn cmd_retry(cfg: &AppConfig, job_id: String) -> Result<ExitCode> {
    let db = tokio::task::spawn_blocking(|| -> Result<_> { Ok(Database::open(&db_path()?)?) })
        .await??;
    let job = retry_job(&db, cfg, &job_id).await?;
    println!("{}", serde_json::to_string_pretty(&job)?);
    Ok(exit_code_for_job_status(job.status))
}

pub async fn cmd_cancel(cfg: &AppConfig, job_id: String) -> Result<ExitCode> {
    let db = tokio::task::spawn_blocking(|| -> Result<_> { Ok(Database::open(&db_path()?)?) })
        .await??;
    let job = cancel_job(&db, cfg, &job_id).await?;
    println!("{}", serde_json::to_string_pretty(&job)?);
    Ok(ExitCode::SUCCESS)
}

pub async fn cmd_resolve_review(
    cfg: &AppConfig,
    job_id: String,
    mark_published: bool,
    release_url: Option<String>,
) -> Result<ExitCode> {
    let db = tokio::task::spawn_blocking(|| -> Result<_> { Ok(Database::open(&db_path()?)?) })
        .await??;
    let job = resolve_needs_review_job(&db, cfg, &job_id, mark_published, release_url).await?;
    println!("{}", serde_json::to_string_pretty(&job)?);
    Ok(ExitCode::SUCCESS)
}
