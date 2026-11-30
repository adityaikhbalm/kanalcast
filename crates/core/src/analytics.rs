use crate::models::{
    AlgorithmReport, BestTimeSlot, DiagnosticFinding, Platform, PlatformSummary,
    VideoMetricSnapshot, YoutubeTrendingPulse,
};
use chrono::{DateTime, Datelike, Offset, Timelike, Utc};
use chrono_tz::Tz;
use std::collections::HashMap;

const WEEKDAYS_ID: [&str; 7] = [
    "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu",
];

/// Builds a unified cross-platform Algorithm & Content Intelligence report from local SQLite
/// metric snapshots. Strictly uses real synced data with zero fabricated benchmarks or priors.
pub fn build_algorithm_report(
    snapshots: &[VideoMetricSnapshot],
    timezone: &str,
) -> AlgorithmReport {
    build_algorithm_report_with_realtime(snapshots, timezone, None, None, None)
}

/// Converts Meta's `online_followers` 24-hour array (keyed in Pacific Time `America/Los_Angeles`)
/// into the user's configured local timezone (`tz`).
pub fn shift_pacific_hours_to_tz(pacific_hours: &[u64], tz: Tz) -> Vec<u64> {
    if pacific_hours.len() != 24 {
        return Vec::new();
    }
    let now_utc = Utc::now();
    let pacific_offset = now_utc
        .with_timezone(&chrono_tz::America::Los_Angeles)
        .offset()
        .fix()
        .local_minus_utc();
    let local_offset = now_utc
        .with_timezone(&tz)
        .offset()
        .fix()
        .local_minus_utc();
    let delta_hours = ((local_offset - pacific_offset) / 3600).rem_euclid(24) as usize;

    let mut shifted = vec![0u64; 24];
    for (pacific_hr, &count) in pacific_hours.iter().enumerate() {
        let local_hr = (pacific_hr + delta_hours) % 24;
        shifted[local_hr] = count;
    }
    shifted
}

/// Extended report builder combining strictly verifiable real data sources:
/// 1. Own channel synced post snapshots (all 5 platforms)
/// 2. Realtime Instagram Graph API `online_followers` (converted from Pacific Time to user's timezone)
/// 3. Live YouTube `chart=mostPopular` trending publish timestamps (used for YouTube when own YT videos < 3)
pub fn build_algorithm_report_with_realtime(
    snapshots: &[VideoMetricSnapshot],
    timezone: &str,
    ig_online_followers_pacific: Option<Vec<u64>>,
    ig_online_updated_at: Option<DateTime<Utc>>,
    yt_trending_pulse: Option<&YoutubeTrendingPulse>,
) -> AlgorithmReport {
    let tz: Tz = timezone.parse().unwrap_or(chrono_tz::Asia::Jakarta);
    let ig_online_local = ig_online_followers_pacific
        .filter(|v| v.len() == 24 && v.iter().any(|&c| c > 0))
        .map(|v| shift_pacific_hours_to_tz(&v, tz));

    let mut summaries = Vec::new();
    let mut diagnostics = Vec::new();
    let mut health_accumulator = Vec::new();

    for platform in Platform::all() {
        let posts: Vec<&VideoMetricSnapshot> = snapshots
            .iter()
            .filter(|s| s.platform == platform)
            .collect();

        let total_views: u64 = posts.iter().map(|p| p.views).sum();
        let total_watch_hours: f64 =
            posts.iter().map(|p| p.watch_time_minutes).sum::<f64>() / 60.0;

        let avg_engagement_rate = if posts.is_empty() {
            0.0
        } else {
            let sum: f64 = posts
                .iter()
                .map(|p| {
                    if p.views == 0 {
                        0.0
                    } else {
                        ((p.likes + p.comments + p.shares + p.saves) as f64 / p.views as f64)
                            * 100.0
                    }
                })
                .sum();
            sum / posts.len() as f64
        };

        let avg_view_percentage = {
            let valid: Vec<f64> = posts
                .iter()
                .map(|p| p.avg_view_percentage)
                .filter(|v| *v > 0.0)
                .collect();
            if valid.is_empty() {
                0.0
            } else {
                valid.iter().sum::<f64>() / valid.len() as f64
            }
        };

        summaries.push(PlatformSummary {
            platform,
            tracked_posts: posts.len(),
            total_views,
            avg_engagement_rate,
            avg_view_percentage,
            total_watch_hours,
        });

        if !posts.is_empty() {
            let platform_score = evaluate_platform_health(
                platform,
                &posts,
                avg_engagement_rate,
                avg_view_percentage,
                &mut diagnostics,
            );
            health_accumulator.push(platform_score);
        }
    }

    if snapshots.is_empty() {
        diagnostics.push(DiagnosticFinding {
            severity: "info".into(),
            platform: None,
            metric: "Cold Start Mode".into(),
            summary: "Belum ada data analitik tersinkronisasi dari 5 platform.".into(),
            action: "Hubungkan API YouTube/Meta/Threads/TikTok di menu Pengaturan lalu klik 'Sync Analytics Sekarang' untuk menarik metrik asli akunmu.".into(),
        });
    }

    let BestTimesResult {
        global_heatmap: heatmap_wib,
        platform_heatmaps,
        platform_heatmap_sources,
        best_slots,
    } = compute_best_times(snapshots, tz, ig_online_local.as_deref(), yt_trending_pulse);

    let mut top_performing = snapshots.to_vec();
    top_performing.sort_by_key(|v| std::cmp::Reverse(v.views));
    top_performing.truncate(8);

    let overall_health_score = if health_accumulator.is_empty() {
        0
    } else {
        (health_accumulator.iter().sum::<f64>() / health_accumulator.len() as f64)
            .round()
            .clamp(10.0, 100.0) as u8
    };

    let has_realtime_market = ig_online_local.is_some()
        || yt_trending_pulse
            .map(|p| !p.samples.is_empty())
            .unwrap_or(false);

    let data_mode = if snapshots.is_empty() {
        if has_realtime_market {
            "market_realtime_only".into()
        } else {
            "no_data".into()
        }
    } else if snapshots.len() < 8 {
        "hybrid_early_channel".into()
    } else {
        "channel_empirical".into()
    };

    AlgorithmReport {
        generated_at: Utc::now(),
        timezone: tz.name().to_string(),
        overall_health_score,
        platform_summaries: summaries,
        best_slots,
        heatmap_wib,
        platform_heatmaps,
        platform_heatmap_sources,
        instagram_online_followers: ig_online_local,
        instagram_online_updated_at: ig_online_updated_at,
        youtube_trending_updated_at: yt_trending_pulse.map(|p| p.fetched_at),
        diagnostics,
        top_performing,
        data_mode,
    }
}

fn evaluate_platform_health(
    platform: Platform,
    posts: &[&VideoMetricSnapshot],
    avg_eng: f64,
    avg_view_pct: f64,
    diagnostics: &mut Vec<DiagnosticFinding>,
) -> f64 {
    let mut score: f64 = 70.0;

    match platform {
        Platform::Youtube => {
            if avg_view_pct >= 45.0 {
                score += 18.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "good".into(),
                    platform: Some(Platform::Youtube),
                    metric: format!("Avg View Percentage {avg_view_pct:.1}%"),
                    summary: "Retensi YouTube melampaui ambang distribusi Browse/Suggested (>=45%).".into(),
                    action: "Pertahankan pacing visual dan narasi; fokus uji variasi thumbnail dan judul untuk memperluas impresi.".into(),
                });
            } else if avg_view_pct > 0.0 && avg_view_pct < 35.0 {
                score -= 16.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "warn".into(),
                    platform: Some(Platform::Youtube),
                    metric: format!("Avg View Percentage {avg_view_pct:.1}%"),
                    summary: "Retensi rata-rata di bawah 35% menghambat rekomendasi algoritma Browse.".into(),
                    action: "Periksa kurva drop-off di 30 detik pertama; potong intro yang bertele-tele dan langsung tampilkan inti topik di 5 detik awal.".into(),
                });
            }

            for p in posts.iter().take(3) {
                if let Some(early) = p
                    .retention_curve
                    .iter()
                    .find(|pt| pt.elapsed_pct >= 8.0 && pt.elapsed_pct <= 15.0)
                {
                    if early.watch_pct < 62.0 {
                        score -= 8.0;
                        diagnostics.push(DiagnosticFinding {
                            severity: "warn".into(),
                            platform: Some(Platform::Youtube),
                            metric: format!("Intro Drop-Off ({:.0}% tersisa)", early.watch_pct),
                            summary: format!(
                                "Video '{}' kehilangan >38% penonton di 10% durasi awal.",
                                p.title
                            ),
                            action: "Cocokkan kalimat pembuka 10 detik pertama secara langsung dengan janji judul dan thumbnail.".into(),
                        });
                        break;
                    }
                }
            }

            let mut browse_share = 0.0;
            let mut search_share = 0.0;
            let mut count = 0usize;
            for p in posts {
                if !p.traffic_sources.is_empty() {
                    browse_share += p.traffic_sources.get("BROWSE").copied().unwrap_or(0.0)
                        + p.traffic_sources.get("SUGGESTED").copied().unwrap_or(0.0);
                    search_share += p.traffic_sources.get("YT_SEARCH").copied().unwrap_or(0.0);
                    count += 1;
                }
            }
            if count > 0 {
                let avg_browse = browse_share / count as f64;
                let avg_search = search_share / count as f64;
                if avg_browse < 25.0 && avg_search > 45.0 {
                    diagnostics.push(DiagnosticFinding {
                        severity: "tip".into(),
                        platform: Some(Platform::Youtube),
                        metric: format!("Search {avg_search:.0}% vs Browse {avg_browse:.0}%"),
                        summary: "Trafik masih didominasi pencarian (evergreen), potensi rekomendasi Browse/Suggested belum terbuka maksimal.".into(),
                        action: "Buat judul yang memicu rasa ingin tahu lebih luas dan gunakan thumbnail dengan 1 subjek kontras.".into(),
                    });
                }
            }
        }
        Platform::Instagram => {
            let save_share_rate: f64 = posts
                .iter()
                .map(|p| {
                    if p.views == 0 {
                        0.0
                    } else {
                        ((p.saves + p.shares) as f64 / p.views as f64) * 100.0
                    }
                })
                .sum::<f64>()
                / posts.len() as f64;
            if save_share_rate >= 2.5 {
                score += 15.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "good".into(),
                    platform: Some(Platform::Instagram),
                    metric: format!("Save+Share Rate {save_share_rate:.2}%"),
                    summary: "Sinyal distribusi Reels (Saves & DM Shares) sangat kuat.".into(),
                    action: "Pertahankan format visual padat 30-45 detik dengan poin utama yang mudah disimpan.".into(),
                });
            } else {
                score -= 6.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "tip".into(),
                    platform: Some(Platform::Instagram),
                    metric: format!("Save+Share Rate {save_share_rate:.2}%"),
                    summary: "Algoritma Reels memprioritaskan Shares & Saves dibanding sekadar Likes.".into(),
                    action: "Akhiri klip Reels dengan ringkasan 1 kalimat yang layak disimpan atau dikirim ke teman.".into(),
                });
            }
        }
        Platform::Tiktok => {
            if avg_eng >= 6.0 {
                score += 14.0;
            } else if avg_eng < 3.0 {
                score -= 8.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "warn".into(),
                    platform: Some(Platform::Tiktok),
                    metric: format!("Engagement Rate {avg_eng:.2}%"),
                    summary: "Interaksi TikTok masih rendah (<3%).".into(),
                    action: "Pastikan 2 detik pertama langsung menampilkan visual paling kontras dan teks hook jelas di zona aman atas.".into(),
                });
            }
        }
        Platform::Facebook => {
            if avg_eng >= 4.0 {
                score += 10.0;
            }
        }
        Platform::Threads => {
            let convo_rate: f64 = posts
                .iter()
                .map(|p| {
                    if p.views == 0 {
                        0.0
                    } else {
                        ((p.comments + p.shares) as f64 / p.views as f64) * 100.0
                    }
                })
                .sum::<f64>()
                / posts.len() as f64;
            if convo_rate >= 2.0 {
                score += 14.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "good".into(),
                    platform: Some(Platform::Threads),
                    metric: format!("Reply+Repost Rate {convo_rate:.2}%"),
                    summary: "Sinyal percakapan Threads (Replies, Reposts, Quotes) kuat dan mendorong distribusi feed.".into(),
                    action: "Pertahankan pola 1 temuan ringkas dan 1 pertanyaan terbuka untuk memicu diskusi organik.".into(),
                });
            } else {
                score -= 5.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "tip".into(),
                    platform: Some(Platform::Threads),
                    metric: format!("Reply+Repost Rate {convo_rate:.2}%"),
                    summary: "Distribusi Threads sangat bergantung pada balasan (replies) di 1 jam pertama.".into(),
                    action: "Tutup post dengan pertanyaan spesifik dan balas 3-5 komentar pertama secara aktif.".into(),
                });
            }
        }
    }

    score.clamp(20.0, 100.0)
}

type HeatmapMatrix = Vec<Vec<f64>>;

struct BestTimesResult {
    global_heatmap: HeatmapMatrix,
    platform_heatmaps: HashMap<String, HeatmapMatrix>,
    platform_heatmap_sources: HashMap<String, String>,
    best_slots: Vec<BestTimeSlot>,
}

fn zero_heatmap() -> HeatmapMatrix {
    vec![vec![0.0_f64; 24]; 7]
}

/// Computes strictly real-data 7x24 heatmaps and ranked Best-Time slots.
/// Zero hardcoded benchmarks: platforms without synced posts or official realtime signals remain empty.
fn compute_best_times(
    snapshots: &[VideoMetricSnapshot],
    tz: Tz,
    ig_online_local: Option<&[u64]>,
    yt_trending_pulse: Option<&YoutubeTrendingPulse>,
) -> BestTimesResult {
    let mut platform_heatmaps: HashMap<String, HeatmapMatrix> = HashMap::new();
    let mut platform_heatmap_sources: HashMap<String, String> = HashMap::new();

    // 1. Empirical own-channel performance buckets per platform
    let mut per_platform_buckets: HashMap<(Platform, u8, u8), (f64, usize)> = HashMap::new();
    let mut per_platform_counts: HashMap<Platform, usize> = HashMap::new();
    let max_views = snapshots
        .iter()
        .map(|s| s.views)
        .max()
        .unwrap_or(1)
        .max(1) as f64;

    for snap in snapshots {
        let local = snap.published_at.with_timezone(&tz);
        let wd = local.weekday().num_days_from_monday() as u8;
        let hr = local.hour() as u8;
        let eng = if snap.views > 0 {
            ((snap.likes + snap.comments + snap.shares + snap.saves) as f64 / snap.views as f64)
                * 10.0
        } else {
            0.0
        };
        let quality = ((snap.views as f64 / max_views) * 0.65
            + (snap.avg_view_percentage / 100.0) * 0.25
            + eng.min(1.0) * 0.10)
            .clamp(0.15, 1.0);

        let entry = per_platform_buckets
            .entry((snap.platform, wd, hr))
            .or_insert((0.0, 0));
        entry.0 += quality;
        entry.1 += 1;
        *per_platform_counts.entry(snap.platform).or_insert(0) += 1;
    }

    for p in Platform::all() {
        let cnt = per_platform_counts.get(&p).copied().unwrap_or(0);
        if cnt == 0 {
            continue;
        }
        let mut pmap = zero_heatmap();
        for ((plat, wd, hr), (sum, c)) in &per_platform_buckets {
            if *plat == p {
                pmap[*wd as usize][*hr as usize] = (*sum / *c as f64).clamp(0.15, 1.0);
            }
        }
        platform_heatmaps.insert(p.as_str().to_string(), pmap);
        platform_heatmap_sources.insert(p.as_str().to_string(), format!("empirical ({cnt} posts)"));
    }

    // 2. Realtime Instagram `online_followers` (already shifted from Pacific Time -> user's local tz)
    let mut ig_peak_hours: Vec<(u8, f64)> = Vec::new();
    if let Some(online) = ig_online_local.filter(|v| v.len() == 24) {
        let max_online = online.iter().copied().max().unwrap_or(0);
        if max_online > 0 {
            let mut ig_map = platform_heatmaps
                .remove("instagram")
                .unwrap_or_else(zero_heatmap);
            let has_own_ig = per_platform_counts
                .get(&Platform::Instagram)
                .copied()
                .unwrap_or(0)
                > 0;
            for row in ig_map.iter_mut() {
                for (hr, cell) in row.iter_mut().enumerate() {
                    let ratio = (online[hr] as f64 / max_online as f64).clamp(0.0, 1.0);
                    *cell = if has_own_ig && *cell > 0.0 {
                        (*cell * 0.30 + ratio * 0.70).clamp(0.05, 1.0)
                    } else {
                        ratio
                    };
                }
            }
            platform_heatmaps.insert("instagram".to_string(), ig_map);
            platform_heatmap_sources.insert(
                "instagram".to_string(),
                "Instagram online_followers (realtime)".to_string(),
            );

            for (hr, &cnt) in online.iter().enumerate() {
                if cnt > 0 {
                    ig_peak_hours.push((hr as u8, (cnt as f64 / max_online as f64) * 100.0));
                }
            }
            ig_peak_hours.sort_by(|a, b| {
                b.1.partial_cmp(&a.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
    }

    // 3. Live YouTube Trending (`chart=mostPopular`) publish-time distribution when own YT videos < 3
    let own_yt_count = per_platform_counts
        .get(&Platform::Youtube)
        .copied()
        .unwrap_or(0);
    let mut yt_trending_slots: Vec<(u8, u8, f64)> = Vec::new();
    let mut yt_trending_label: Option<String> = None;

    if own_yt_count < 3 {
        if let Some(pulse) = yt_trending_pulse.filter(|p| !p.samples.is_empty()) {
            let mut yt_buckets: HashMap<(u8, u8), f64> = HashMap::new();
            for sample in &pulse.samples {
                let local = sample.published_at.with_timezone(&tz);
                let wd = local.weekday().num_days_from_monday() as u8;
                let hr = local.hour() as u8;
                let weight = (sample.views_per_hour.max(1.0)).ln().max(1.0);
                *yt_buckets.entry((wd, hr)).or_insert(0.0) += weight;
            }
            let max_w = yt_buckets
                .values()
                .copied()
                .fold(0.0_f64, f64::max);
            if max_w > 0.0 {
                let mut yt_map = platform_heatmaps
                    .remove("youtube")
                    .unwrap_or_else(zero_heatmap);
                for ((wd, hr), w) in &yt_buckets {
                    let norm = (*w / max_w).clamp(0.15, 1.0);
                    let cell = &mut yt_map[*wd as usize][*hr as usize];
                    *cell = if *cell > 0.0 {
                        (*cell * 0.55 + norm * 0.45).clamp(0.15, 1.0)
                    } else {
                        norm
                    };
                    yt_trending_slots.push((*wd, *hr, norm * 100.0));
                }
                yt_trending_slots.sort_by(|a, b| {
                    b.2.partial_cmp(&a.2)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let label = format!(
                    "YouTube Trending {} ({} videos)",
                    pulse.region_code,
                    pulse.samples.len()
                );
                platform_heatmaps.insert("youtube".to_string(), yt_map);
                platform_heatmap_sources.insert("youtube".to_string(), label.clone());
                yt_trending_label = Some(label);
            }
        }
    }

    // 4. Global heatmap: combine only populated real platform heatmaps (otherwise stays all zeros)
    let mut global_heatmap = zero_heatmap();
    if !platform_heatmaps.is_empty() {
        let mut counts = [[0usize; 24]; 7];
        for pmap in platform_heatmaps.values() {
            for d in 0..7 {
                for h in 0..24 {
                    if pmap[d][h] > 0.0 {
                        global_heatmap[d][h] += pmap[d][h];
                        counts[d][h] += 1;
                    }
                }
            }
        }
        for d in 0..7 {
            for h in 0..24 {
                if counts[d][h] > 0 {
                    global_heatmap[d][h] = (global_heatmap[d][h] / counts[d][h] as f64).clamp(0.0, 1.0);
                }
            }
        }
        let active_sources: Vec<String> = Platform::all()
            .into_iter()
            .filter_map(|p| platform_heatmap_sources.get(p.as_str()).cloned())
            .collect();
        if !active_sources.is_empty() {
            platform_heatmap_sources.insert("all".to_string(), active_sources.join(" + "));
        }
    }

    // 5. Ranked Best-Time slots strictly from real sources (zero hardcoded fallbacks)
    let mut best_slots = Vec::new();
    for platform in Platform::all() {
        let mut candidates: Vec<BestTimeSlot> = Vec::new();
        for ((p, wd, hr), (sum, cnt)) in &per_platform_buckets {
            if *p == platform {
                candidates.push(BestTimeSlot {
                    platform,
                    weekday: *wd,
                    weekday_label: WEEKDAYS_ID[*wd as usize].to_string(),
                    hour_local: *hr,
                    score: (*sum / *cnt as f64) * 100.0,
                    source: format!("empirical ({cnt} posts)"),
                });
            }
        }

        if platform == Platform::Instagram && !ig_peak_hours.is_empty() && candidates.len() < 2 {
            let today_wd = Utc::now()
                .with_timezone(&tz)
                .weekday()
                .num_days_from_monday() as u8;
            for &(hr, score) in ig_peak_hours.iter().take(2) {
                if !candidates
                    .iter()
                    .any(|c| c.weekday == today_wd && c.hour_local == hr)
                {
                    candidates.push(BestTimeSlot {
                        platform,
                        weekday: today_wd,
                        weekday_label: WEEKDAYS_ID[today_wd as usize].to_string(),
                        hour_local: hr,
                        score: score.clamp(10.0, 100.0),
                        source: "Instagram online_followers (realtime)".into(),
                    });
                }
            }
        }

        if platform == Platform::Youtube && candidates.len() < 2 {
            if let Some(ref label) = yt_trending_label {
                for &(wd, hr, score) in yt_trending_slots.iter().take(2) {
                    if !candidates
                        .iter()
                        .any(|c| c.weekday == wd && c.hour_local == hr)
                    {
                        candidates.push(BestTimeSlot {
                            platform,
                            weekday: wd,
                            weekday_label: WEEKDAYS_ID[wd as usize].to_string(),
                            hour_local: hr,
                            score: score.clamp(10.0, 100.0),
                            source: label.clone(),
                        });
                    }
                }
            }
        }

        candidates.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        best_slots.extend(candidates.into_iter().take(2));
    }

    BestTimesResult {
        global_heatmap,
        platform_heatmaps,
        platform_heatmap_sources,
        best_slots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::YoutubeTrendingSample;
    use chrono::TimeZone;

    #[test]
    fn empty_state_returns_zero_score_and_empty_heatmaps() {
        let rep = build_algorithm_report(&[], "Asia/Jakarta");
        assert_eq!(rep.data_mode, "no_data");
        assert_eq!(rep.overall_health_score, 0);
        assert!(rep.best_slots.is_empty());
        assert!(rep.platform_heatmaps.is_empty());
        assert!(rep.heatmap_wib.iter().flatten().all(|&v| v == 0.0));
        assert_eq!(rep.diagnostics.len(), 1);
    }

    #[test]
    fn pacific_online_followers_shifts_to_jakarta_timezone() {
        let mut pacific = vec![0u64; 24];
        pacific[5] = 500; // 05:00 Pacific -> 19:00 (PDT) or 20:00 (PST) WIB
        let jakarta: Tz = "Asia/Jakarta".parse().unwrap();
        let shifted = shift_pacific_hours_to_tz(&pacific, jakarta);
        assert_eq!(shifted.len(), 24);
        assert_eq!(shifted[5], 0);
        assert!(shifted[19] == 500 || shifted[20] == 500);
    }

    #[test]
    fn youtube_trending_pulse_populates_only_youtube_and_global() {
        let pulse = YoutubeTrendingPulse {
            region_code: "ID".into(),
            fetched_at: Utc::now(),
            samples: vec![
                YoutubeTrendingSample {
                    published_at: Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap(), // 19:00 WIB Sunday
                    views_per_hour: 25_000.0,
                },
                YoutubeTrendingSample {
                    published_at: Utc.with_ymd_and_hms(2026, 11, 27, 12, 0, 0).unwrap(), // 19:00 WIB Friday
                    views_per_hour: 18_000.0,
                },
            ],
        };
        let rep = build_algorithm_report_with_realtime(
            &[],
            "Asia/Jakarta",
            None,
            None,
            Some(&pulse),
        );
        assert_eq!(rep.data_mode, "market_realtime_only");
        assert!(rep.platform_heatmaps.contains_key("youtube"));
        assert!(!rep.platform_heatmaps.contains_key("tiktok"));
        assert!(!rep.platform_heatmaps.contains_key("facebook"));
        assert_eq!(rep.best_slots.len(), 2);
        assert!(rep.best_slots[0].source.contains("YouTube Trending ID (2 videos)"));
    }
}
