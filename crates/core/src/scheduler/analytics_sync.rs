use super::AnalyticsSyncSummary;
use crate::config::AppConfig;
use crate::db::Database;
use crate::error::Result;
use crate::http::sanitize_error_text;
use crate::models::{Platform, VideoMetricSnapshot, YoutubeTrendingPulse, YoutubeTrendingSample};
use crate::platforms::meta::MetaClient;
use crate::platforms::threads::ThreadsClient;
use crate::platforms::tiktok::TiktokClient;
use crate::platforms::youtube::YoutubeClient;
use crate::storage::R2Client;
use chrono::Utc;
use std::collections::HashMap;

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
        let _ = R2Client::from_config_with_options_async(cfg, true).await?;
    }
    let need_local_insights = db.is_some();
    let yt_fut = async {
        match YoutubeClient::from_config_async(cfg).await {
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
        match MetaClient::from_config_async(cfg).await {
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
        match TiktokClient::from_env_or_store_async().await {
            Ok(tt) => match tt.sync_analytics(20).await {
                Ok(snaps) => (Platform::Tiktok.as_str().to_string(), snaps, None),
                Err(e) => (Platform::Tiktok.as_str().to_string(), Vec::new(), Some(e.to_string())),
            },
            Err(e) => (Platform::Tiktok.as_str().to_string(), Vec::new(), Some(e.to_string())),
        }
    };

    let th_fut = async {
        match ThreadsClient::from_config_async(cfg).await {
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
            Some(R2Client::from_config_with_options_async(cfg, true).await?)
        } else {
            R2Client::from_config_async(cfg).await.ok()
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

