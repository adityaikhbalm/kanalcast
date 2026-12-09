use crate::args::AnalyticsAction;
use anyhow::Result;
use kanalcast_core::config::{db_path, AppConfig};
use kanalcast_core::db::Database;
use kanalcast_core::scheduler::sync_all_analytics_with_options;
use kanalcast_core::services::CoreServices;
use kanalcast_core::storage::R2Client;
use std::process::ExitCode;
use std::sync::Arc;

/// Returns true only when the platform error clearly indicates that the platform is
/// intentionally unconfigured (missing credentials / tokens), rather than an API/network failure.
pub fn is_unconfigured_platform_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("not configured")
        || lower.contains("missing youtube_")
        || lower.contains("missing meta_")
        || lower.contains("missing threads_")
        || lower.contains("missing tiktok_")
        || lower.contains("not connected")
        || lower.contains("sign in to ")
}

/// Decides whether `analytics sync` should exit with a non-zero code.
/// By default, ANY configured platform error fails the command so CI cron catches silent regressions.
/// With `allow_partial`, the command succeeds as long as at least one platform synced cleanly.
pub fn should_fail_analytics_sync(
    per_platform: &[(String, usize, Option<String>)],
    allow_partial: bool,
) -> bool {
    let any_succeeded = per_platform.iter().any(|(_, _, err)| err.is_none());
    let configured_errors = per_platform
        .iter()
        .filter(|(_, _, err)| {
            err.as_deref()
                .map(|e| !is_unconfigured_platform_error(e))
                .unwrap_or(false)
        })
        .count();
    if configured_errors == 0 {
        return false;
    }
    if allow_partial {
        !any_succeeded
    } else {
        true
    }
}

pub async fn cmd_analytics(cfg: &AppConfig, action: AnalyticsAction) -> Result<ExitCode> {
    match action {
        AnalyticsAction::Sync {
            push_r2,
            ci,
            require_encryption,
            allow_partial,
        } => {
            let db = if ci {
                None
            } else {
                Some(
                    tokio::task::spawn_blocking(|| -> Result<_> {
                        Ok(Database::open(&db_path()?)?)
                    })
                    .await??,
                )
            };
            let summary =
                sync_all_analytics_with_options(db.as_ref(), cfg, push_r2, require_encryption)
                    .await?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
            if should_fail_analytics_sync(&summary.per_platform, allow_partial) {
                return Ok(ExitCode::FAILURE);
            }
        }
        AnalyticsAction::Report {
            pull_r2,
            require_encryption,
            json,
        } => {
            let pulled = if pull_r2 {
                let r2 = R2Client::from_config_with_options_async(cfg, require_encryption).await?;
                Some(r2.pull_analytics().await?)
            } else {
                None
            };
            let report = tokio::task::spawn_blocking(move || -> Result<_> {
                let db = Arc::new(Database::open(&db_path()?)?);
                if let Some(metrics) = pulled {
                    db.upsert_metrics_batch(&metrics)?;
                }
                let services = CoreServices::new(db);
                Ok(services.build_algorithm_report()?)
            })
            .await??;

            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "KanalCast Algorithm Intelligence ({} | mode: {})",
                    report.timezone, report.data_mode
                );
                println!("Overall Health Score: {}/100\n", report.overall_health_score);
                println!("Best Publish Slots ({}):", report.timezone);
                for s in &report.best_slots {
                    println!(
                        "  {:<10} | {:<6} {:02}:00 | score {:>5.1} ({})",
                        s.platform.as_str(),
                        s.weekday_label,
                        s.hour_local,
                        s.score,
                        s.source
                    );
                }
                println!("\nDiagnostics:");
                for d in &report.diagnostics {
                    println!(
                        "  [{}] {}: {}\n        -> {}",
                        d.severity.to_uppercase(),
                        d.metric,
                        d.summary,
                        d.action
                    );
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
