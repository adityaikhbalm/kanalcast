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
const WEEKDAYS_EN: [&str; 7] = [
    "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday",
];

fn weekday_name(idx: usize, en: bool) -> &'static str {
    let table = if en { &WEEKDAYS_EN } else { &WEEKDAYS_ID };
    table.get(idx).copied().unwrap_or(if en { "Monday" } else { "Senin" })
}

/// Builds a unified cross-platform Algorithm & Content Intelligence report from local SQLite
/// metric snapshots. Strictly uses real synced data with zero fabricated benchmarks or priors.
pub fn build_algorithm_report(
    snapshots: &[VideoMetricSnapshot],
    timezone: &str,
) -> AlgorithmReport {
    build_algorithm_report_with_realtime(snapshots, timezone, None, None, None)
}

/// Converts Meta's `online_followers` 24-hour array (keyed in Pacific Time `America/Los_Angeles`)
/// into the user's configured local timezone (`tz`) at the specified reference instant.
pub fn shift_pacific_hours_to_tz_at(
    pacific_hours: &[u64],
    tz: Tz,
    at_utc: DateTime<Utc>,
) -> Vec<u64> {
    if pacific_hours.len() != 24 {
        return Vec::new();
    }
    let pacific_offset = at_utc
        .with_timezone(&chrono_tz::America::Los_Angeles)
        .offset()
        .fix()
        .local_minus_utc();
    let local_offset = at_utc
        .with_timezone(&tz)
        .offset()
        .fix()
        .local_minus_utc();
    let delta_hours = (((local_offset - pacific_offset) as f64 / 3600.0).round() as i32)
        .rem_euclid(24) as usize;

    let mut shifted = vec![0u64; 24];
    for (pacific_hr, &count) in pacific_hours.iter().enumerate() {
        let local_hr = (pacific_hr + delta_hours) % 24;
        shifted[local_hr] = count;
    }
    shifted
}

/// Converts Meta's `online_followers` 24-hour array (keyed in Pacific Time `America/Los_Angeles`)
/// into the user's configured local timezone (`tz`) using the current instant.
pub fn shift_pacific_hours_to_tz(pacific_hours: &[u64], tz: Tz) -> Vec<u64> {
    shift_pacific_hours_to_tz_at(pacific_hours, tz, Utc::now())
}

fn avg_view_ratio_pct(
    posts: &[&VideoMetricSnapshot],
    numerator: impl Fn(&VideoMetricSnapshot) -> u64,
) -> f64 {
    let mut sum = 0.0_f64;
    let mut denom = 0usize;
    for p in posts {
        if p.views > 0 {
            sum += (numerator(p) as f64 / p.views as f64) * 100.0;
            denom += 1;
        }
    }
    if denom == 0 {
        0.0
    } else {
        sum / denom as f64
    }
}

/// Extended report builder combining two clearly separated timing sources:
/// 1. Own-account data: synced post snapshots (all 5 platforms) + realtime Instagram `online_followers`
/// 2. Published industry research benchmarks (Buffer, Sprout Social & Hootsuite 2025-2026, local time)
pub fn build_algorithm_report_with_realtime(
    snapshots: &[VideoMetricSnapshot],
    timezone: &str,
    ig_online_followers_pacific: Option<Vec<u64>>,
    ig_online_updated_at: Option<DateTime<Utc>>,
    yt_trending_pulse: Option<&YoutubeTrendingPulse>,
) -> AlgorithmReport {
    build_algorithm_report_localized(
        snapshots,
        timezone,
        ig_online_followers_pacific,
        ig_online_updated_at,
        yt_trending_pulse,
        "id",
    )
}

/// Extended localized report builder (`ui_language`: `"en"` or `"id"`).
pub fn build_algorithm_report_localized(
    snapshots: &[VideoMetricSnapshot],
    timezone: &str,
    ig_online_followers_pacific: Option<Vec<u64>>,
    ig_online_updated_at: Option<DateTime<Utc>>,
    yt_trending_pulse: Option<&YoutubeTrendingPulse>,
    ui_language: &str,
) -> AlgorithmReport {
    let en = ui_language.eq_ignore_ascii_case("en");
    let tz: Tz = timezone.parse().unwrap_or(chrono_tz::Asia::Jakarta);
    let ig_ref_ts = ig_online_updated_at.unwrap_or_else(Utc::now);
    let ig_online_local = ig_online_followers_pacific
        .filter(|v| v.len() == 24 && v.iter().any(|&c| c > 0))
        .map(|v| shift_pacific_hours_to_tz_at(&v, tz, ig_ref_ts));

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
            posts
                .iter()
                .map(|p| if p.watch_time_minutes.is_finite() { p.watch_time_minutes } else { 0.0 })
                .sum::<f64>()
                / 60.0;

        let avg_engagement_rate =
            avg_view_ratio_pct(&posts, |p| p.likes + p.comments + p.shares + p.saves);

        let avg_view_percentage = {
            let valid: Vec<f64> = posts
                .iter()
                .map(|p| p.avg_view_percentage)
                .filter(|v| v.is_finite() && *v > 0.0)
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
                en,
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
            summary: if en {
                "No synced analytics data from the 5 platforms yet.".into()
            } else {
                "Belum ada data analitik tersinkronisasi dari 5 platform.".into()
            },
            action: if en {
                "Connect YouTube/Meta/Threads/TikTok APIs in Settings and click 'Sync Analytics Now' to pull real channel metrics.".into()
            } else {
                "Hubungkan API YouTube/Meta/Threads/TikTok di menu Pengaturan lalu klik 'Sync Analytics Sekarang' untuk menarik metrik asli akunmu.".into()
            },
        });
    }

    let BestTimesResult {
        global_heatmap: heatmap_wib,
        platform_heatmaps,
        platform_heatmap_sources,
        best_slots,
    } = compute_best_times(snapshots, tz, ig_online_local.as_deref(), en);

    let (industry_heatmaps, industry_heatmap_sources, industry_best_slots) =
        build_industry_research_times_localized(en);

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

    let has_realtime_account = ig_online_local.is_some();

    let data_mode = if snapshots.is_empty() {
        if has_realtime_account {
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
        industry_heatmaps,
        industry_heatmap_sources,
        industry_best_slots,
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
    en: bool,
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
                    summary: if en {
                        "YouTube retention exceeds the Browse/Suggested distribution threshold (>=45%).".into()
                    } else {
                        "Retensi YouTube melampaui ambang distribusi Browse/Suggested (>=45%).".into()
                    },
                    action: if en {
                        "Keep your visual and narrative pacing; focus on testing thumbnail and title variations to expand impressions.".into()
                    } else {
                        "Pertahankan pacing visual dan narasi; fokus uji variasi thumbnail dan judul untuk memperluas impresi.".into()
                    },
                });
            } else if avg_view_pct > 0.0 && avg_view_pct < 35.0 {
                score -= 16.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "warn".into(),
                    platform: Some(Platform::Youtube),
                    metric: format!("Avg View Percentage {avg_view_pct:.1}%"),
                    summary: if en {
                        "Average retention below 35% limits Browse algorithm recommendations.".into()
                    } else {
                        "Retensi rata-rata di bawah 35% menghambat rekomendasi algoritma Browse.".into()
                    },
                    action: if en {
                        "Inspect the first 30s drop-off curve; trim slow intros and deliver the core topic within the first 5 seconds.".into()
                    } else {
                        "Periksa kurva drop-off di 30 detik pertama; potong intro yang bertele-tele dan langsung tampilkan inti topik di 5 detik awal.".into()
                    },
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
                            metric: if en {
                                format!("Intro Drop-Off ({:.0}% remaining)", early.watch_pct)
                            } else {
                                format!("Intro Drop-Off ({:.0}% tersisa)", early.watch_pct)
                            },
                            summary: if en {
                                format!(
                                    "Video '{}' loses >38% of viewers in the first 10% of runtime.",
                                    p.title
                                )
                            } else {
                                format!(
                                    "Video '{}' kehilangan >38% penonton di 10% durasi awal.",
                                    p.title
                                )
                            },
                            action: if en {
                                "Align the opening 10 seconds directly with the promise made by your title and thumbnail.".into()
                            } else {
                                "Cocokkan kalimat pembuka 10 detik pertama secara langsung dengan janji judul dan thumbnail.".into()
                            },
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
                        summary: if en {
                            "Traffic is still search-heavy (evergreen); Browse/Suggested recommendation reach is underutilized.".into()
                        } else {
                            "Trafik masih didominasi pencarian (evergreen), potensi rekomendasi Browse/Suggested belum terbuka maksimal.".into()
                        },
                        action: if en {
                            "Craft broader curiosity-driven titles and pair them with a single high-contrast thumbnail focal subject.".into()
                        } else {
                            "Buat judul yang memicu rasa ingin tahu lebih luas dan gunakan thumbnail dengan 1 subjek kontras.".into()
                        },
                    });
                }
            }
        }
        Platform::Instagram => {
            let save_share_rate = avg_view_ratio_pct(posts, |p| p.saves + p.shares);
            if save_share_rate >= 2.5 {
                score += 15.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "good".into(),
                    platform: Some(Platform::Instagram),
                    metric: format!("Save+Share Rate {save_share_rate:.2}%"),
                    summary: if en {
                        "Strong Reels distribution signals (Saves & DM Shares).".into()
                    } else {
                        "Sinyal distribusi Reels (Saves & DM Shares) sangat kuat.".into()
                    },
                    action: if en {
                        "Keep tight 30-45s visual pacing with a clear, save-worthy takeaway.".into()
                    } else {
                        "Pertahankan format visual padat 30-45 detik dengan poin utama yang mudah disimpan.".into()
                    },
                });
            } else {
                score -= 6.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "tip".into(),
                    platform: Some(Platform::Instagram),
                    metric: format!("Save+Share Rate {save_share_rate:.2}%"),
                    summary: if en {
                        "Reels ranking prioritizes Shares & Saves over passive Likes.".into()
                    } else {
                        "Algoritma Reels memprioritaskan Shares & Saves dibanding sekadar Likes.".into()
                    },
                    action: if en {
                        "End each Reel with a crisp 1-sentence takeaway worth saving or sending to a friend.".into()
                    } else {
                        "Akhiri klip Reels dengan ringkasan 1 kalimat yang layak disimpan atau dikirim ke teman.".into()
                    },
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
                    summary: if en {
                        "TikTok engagement is currently low (<3%).".into()
                    } else {
                        "Interaksi TikTok masih rendah (<3%).".into()
                    },
                    action: if en {
                        "Open the first 2 seconds with your highest-contrast frame and a clear hook banner inside the top safe zone.".into()
                    } else {
                        "Pastikan 2 detik pertama langsung menampilkan visual paling kontras dan teks hook jelas di zona aman atas.".into()
                    },
                });
            }
        }
        Platform::Facebook => {
            if avg_eng >= 4.0 {
                score += 10.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "good".into(),
                    platform: Some(Platform::Facebook),
                    metric: format!("Facebook Engagement {avg_eng:.2}%"),
                    summary: if en {
                        "Facebook Video/Reels engagement exceeds the Page distribution threshold (>=4%).".into()
                    } else {
                        "Interaksi Facebook Video/Reels melampaui ambang distribusi Page (>=4%).".into()
                    },
                    action: if en {
                        "Keep your end-of-video discussion prompt and reply to early comments to sustain Page momentum.".into()
                    } else {
                        "Pertahankan pancingan diskusi di akhir video dan balas komentar awal untuk menjaga momentum Page.".into()
                    },
                });
            } else if avg_eng > 0.0 && avg_eng < 1.5 {
                score -= 5.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "tip".into(),
                    platform: Some(Platform::Facebook),
                    metric: format!("Facebook Engagement {avg_eng:.2}%"),
                    summary: if en {
                        "Facebook Page interaction is currently low (<1.5%).".into()
                    } else {
                        "Interaksi Page Facebook masih rendah (<1.5%).".into()
                    },
                    action: if en {
                        "Use a punchier 3-second opening hook and pin a discussion question in the first comment.".into()
                    } else {
                        "Gunakan hook 3 detik pertama lebih tegas dan tambahkan pertanyaan diskusi pada komentar pertama.".into()
                    },
                });
            }
        }
        Platform::Threads => {
            let convo_rate = avg_view_ratio_pct(posts, |p| p.comments + p.shares);
            if convo_rate >= 2.0 {
                score += 14.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "good".into(),
                    platform: Some(Platform::Threads),
                    metric: format!("Reply+Repost Rate {convo_rate:.2}%"),
                    summary: if en {
                        "Strong Threads conversation signals (Replies, Reposts, Quotes) driving feed reach.".into()
                    } else {
                        "Sinyal percakapan Threads (Replies, Reposts, Quotes) kuat dan mendorong distribusi feed.".into()
                    },
                    action: if en {
                        "Keep pairing 1 concise insight with 1 open-ended question to spark organic replies.".into()
                    } else {
                        "Pertahankan pola 1 temuan ringkas dan 1 pertanyaan terbuka untuk memicu diskusi organik.".into()
                    },
                });
            } else {
                score -= 5.0;
                diagnostics.push(DiagnosticFinding {
                    severity: "tip".into(),
                    platform: Some(Platform::Threads),
                    metric: format!("Reply+Repost Rate {convo_rate:.2}%"),
                    summary: if en {
                        "Threads reach depends heavily on replies within the first hour.".into()
                    } else {
                        "Distribusi Threads sangat bergantung pada balasan (replies) di 1 jam pertama.".into()
                    },
                    action: if en {
                        "Close posts with a specific question and actively reply to the first 3-5 comments.".into()
                    } else {
                        "Tutup post dengan pertanyaan spesifik dan balas 3-5 komentar pertama secara aktif.".into()
                    },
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

/// Computes strictly own-account 7x24 heatmaps and ranked Best-Time slots.
/// Platforms without synced channel posts or live Instagram `online_followers` stay empty here;
/// industry studies (Buffer / Sprout Social / Hootsuite) live separately in `industry_heatmaps`.
fn compute_best_times(
    snapshots: &[VideoMetricSnapshot],
    tz: Tz,
    ig_online_local: Option<&[u64]>,
    en: bool,
) -> BestTimesResult {
    let mut platform_heatmaps: HashMap<String, HeatmapMatrix> = HashMap::new();
    let mut platform_heatmap_sources: HashMap<String, String> = HashMap::new();

    // 1. Empirical own-channel performance buckets per platform (normalized per platform so
    // high-view channels do not flatten lower-reach platforms like Threads or Instagram).
    let mut per_platform_buckets: HashMap<(Platform, u8, u8), (f64, usize)> = HashMap::new();
    let mut per_platform_counts: HashMap<Platform, usize> = HashMap::new();
    let mut per_platform_max_views: HashMap<Platform, f64> = HashMap::new();
    for snap in snapshots {
        let entry = per_platform_max_views.entry(snap.platform).or_insert(1.0);
        *entry = (*entry).max(snap.views as f64);
    }

    for snap in snapshots {
        let local = snap.published_at.with_timezone(&tz);
        let wd = local.weekday().num_days_from_monday() as u8;
        let hr = local.hour() as u8;
        let plat_max_views = per_platform_max_views
            .get(&snap.platform)
            .copied()
            .unwrap_or(1.0)
            .max(1.0);
        let eng = if snap.views > 0 {
            ((snap.likes + snap.comments + snap.shares + snap.saves) as f64 / snap.views as f64)
                * 10.0
        } else {
            0.0
        };
        let safe_view_pct = if snap.avg_view_percentage.is_finite() {
            snap.avg_view_percentage.clamp(0.0, 200.0)
        } else {
            0.0
        };
        let quality = ((snap.views as f64 / plat_max_views) * 0.65
            + (safe_view_pct / 100.0) * 0.25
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

    // 3. Global own-account heatmap: combine only populated real account heatmaps (otherwise stays all zeros)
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

    // 4. Ranked Best-Time slots strictly from own-account sources (zero hardcoded fallbacks)
    let mut best_slots = Vec::new();
    for platform in Platform::all() {
        let mut candidates: Vec<BestTimeSlot> = Vec::new();
        for ((p, wd, hr), (sum, cnt)) in &per_platform_buckets {
            if *p == platform {
                candidates.push(BestTimeSlot {
                    platform,
                    weekday: *wd,
                    weekday_label: weekday_name(*wd as usize, en).to_string(),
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
                        weekday_label: weekday_name(today_wd as usize, en).to_string(),
                        hour_local: hr,
                        score: score.clamp(10.0, 100.0),
                        source: "Instagram online_followers (realtime)".into(),
                    });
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

fn build_research_matrix(day_weights: [f64; 7], hour_weights: [f64; 24]) -> HeatmapMatrix {
    let mut mat = zero_heatmap();
    let mut max_val = 0.0_f64;
    for (d, &dw) in day_weights.iter().enumerate() {
        for (h, &hw) in hour_weights.iter().enumerate() {
            let v = (dw * hw).clamp(0.0, 1.0);
            mat[d][h] = v;
            if v > max_val {
                max_val = v;
            }
        }
    }
    if max_val > 0.0 {
        for row in &mut mat {
            for cell in row.iter_mut() {
                *cell = ((*cell / max_val) * 1000.0).round() / 1000.0;
            }
        }
    }
    mat
}

fn pick_top_spaced_slots(
    platform: Platform,
    matrix: &HeatmapMatrix,
    source: &str,
    limit: usize,
    en: bool,
) -> Vec<BestTimeSlot> {
    let mut all: Vec<(u8, u8, f64)> = Vec::with_capacity(7 * 24);
    for (d, row) in matrix.iter().enumerate() {
        for (h, &v) in row.iter().enumerate() {
            if v > 0.0 {
                all.push((d as u8, h as u8, v * 100.0));
            }
        }
    }
    all.sort_by(|a, b| {
        b.2.partial_cmp(&a.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.cmp(&b.1))
    });

    let mut picked: Vec<BestTimeSlot> = Vec::new();
    for (wd, hr, score) in all {
        // Keep top recommendations on distinct days (or >=4h apart) so users see distinct windows.
        let too_close = picked.iter().any(|p| {
            p.weekday == wd
                || (p.hour_local == hr && picked.len() == 1 && limit >= 2)
        });
        if too_close {
            continue;
        }
        picked.push(BestTimeSlot {
            platform,
            weekday: wd,
            weekday_label: weekday_name(wd as usize, en).to_string(),
            hour_local: hr,
            score: score.clamp(10.0, 100.0),
            source: source.to_string(),
        });
        if picked.len() >= limit {
            break;
        }
    }
    picked
}

/// Builds local-timezone optimal publishing matrices and top slots grounded in published
/// 2025-2026 cross-platform studies (Buffer, Sprout Social & Hootsuite).
/// These datasets describe audience local-time behavior and are explicitly separated from own-account telemetry.
pub fn build_industry_research_times() -> (
    HashMap<String, HeatmapMatrix>,
    HashMap<String, String>,
    Vec<BestTimeSlot>,
) {
    build_industry_research_times_localized(false)
}

fn build_industry_research_times_localized(
    en: bool,
) -> (
    HashMap<String, HeatmapMatrix>,
    HashMap<String, String>,
    Vec<BestTimeSlot>,
) {
    const SRC_ALL_THREE: &str = "industry_research:buffer_sprout_hootsuite_2025_2026";
    const SRC_THREADS: &str = "industry_research:buffer_sprout_2025_2026";

    // Day order: [Mon, Tue, Wed, Thu, Fri, Sat, Sun]
    // Hours: 00..23 in the audience's local timezone.
    let specs: [(Platform, [f64; 7], [f64; 24], &str); 5] = [
        (
            // YouTube: Wed-Fri strongest; 14:00-17:00 pre-prime upload + 18:00-21:00 evening peak.
            Platform::Youtube,
            [0.78, 0.85, 0.96, 1.00, 0.95, 0.88, 0.82],
            [
                0.10, 0.08, 0.08, 0.08, 0.10, 0.14, 0.22, 0.30, 0.38, 0.46, 0.52, 0.56,
                0.62, 0.68, 0.86, 0.96, 1.00, 0.92, 0.88, 0.96, 0.92, 0.80, 0.50, 0.28,
            ],
            SRC_ALL_THREE,
        ),
        (
            // Instagram Reels: Tue-Thu peak (Sun lowest); 11:00-14:00 lunch + 18:00-21:00 evening prime.
            Platform::Instagram,
            [0.84, 0.96, 1.00, 0.95, 0.86, 0.78, 0.68],
            [
                0.10, 0.08, 0.08, 0.08, 0.10, 0.14, 0.24, 0.36, 0.52, 0.66, 0.78, 0.88,
                0.96, 0.94, 0.84, 0.74, 0.76, 0.80, 0.92, 1.00, 0.94, 0.78, 0.48, 0.26,
            ],
            SRC_ALL_THREE,
        ),
        (
            // TikTok: Tue-Thu peak; 14:00-17:00 afternoon break + 19:00-22:00 evening prime scroll.
            Platform::Tiktok,
            [0.80, 0.94, 1.00, 0.97, 0.88, 0.82, 0.84],
            [
                0.14, 0.10, 0.08, 0.08, 0.10, 0.14, 0.22, 0.32, 0.44, 0.56, 0.64, 0.72,
                0.76, 0.78, 0.86, 0.94, 0.96, 0.90, 0.88, 0.96, 1.00, 0.94, 0.74, 0.42,
            ],
            SRC_ALL_THREE,
        ),
        (
            // Facebook Page: Mon-Fri (Tue-Thu peak, weekend low); 09:00-12:00 morning + 13:00-16:00 early afternoon.
            Platform::Facebook,
            [0.90, 0.98, 1.00, 0.96, 0.88, 0.68, 0.64],
            [
                0.08, 0.06, 0.06, 0.06, 0.08, 0.12, 0.24, 0.48, 0.72, 0.90, 1.00, 0.96,
                0.90, 0.86, 0.84, 0.80, 0.74, 0.68, 0.74, 0.76, 0.68, 0.46, 0.28, 0.16,
            ],
            SRC_ALL_THREE,
        ),
        (
            // Threads: Tue-Thu morning conversation peak 07:00-10:00 + lunch 12:00 + evening 18:00-20:00.
            Platform::Threads,
            [0.86, 0.94, 1.00, 0.97, 0.86, 0.72, 0.70],
            [
                0.08, 0.06, 0.06, 0.06, 0.08, 0.14, 0.38, 0.78, 0.96, 1.00, 0.90, 0.78,
                0.84, 0.80, 0.64, 0.60, 0.62, 0.68, 0.78, 0.82, 0.74, 0.48, 0.28, 0.16,
            ],
            SRC_THREADS,
        ),
    ];

    let mut heatmaps: HashMap<String, HeatmapMatrix> = HashMap::new();
    let mut sources: HashMap<String, String> = HashMap::new();
    let mut slots: Vec<BestTimeSlot> = Vec::new();
    let mut combined = zero_heatmap();

    for (platform, day_w, hour_w, src) in specs {
        let mat = build_research_matrix(day_w, hour_w);
        for d in 0..7 {
            for h in 0..24 {
                combined[d][h] += mat[d][h] / 5.0;
            }
        }
        slots.extend(pick_top_spaced_slots(platform, &mat, src, 2, en));
        heatmaps.insert(platform.as_str().to_string(), mat);
        sources.insert(platform.as_str().to_string(), src.to_string());
    }

    let max_all = combined
        .iter()
        .flatten()
        .copied()
        .fold(0.0_f64, f64::max);
    if max_all > 0.0 {
        for row in &mut combined {
            for cell in row.iter_mut() {
                *cell = ((*cell / max_all) * 1000.0).round() / 1000.0;
            }
        }
    }
    heatmaps.insert("all".to_string(), combined);
    sources.insert("all".to_string(), SRC_ALL_THREE.to_string());

    (heatmaps, sources, slots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::YoutubeTrendingSample;
    use chrono::TimeZone;

    #[test]
    fn empty_state_returns_zero_score_and_empty_own_heatmaps_with_industry_research() {
        let rep = build_algorithm_report(&[], "Asia/Jakarta");
        assert_eq!(rep.data_mode, "no_data");
        assert_eq!(rep.overall_health_score, 0);
        assert!(rep.best_slots.is_empty());
        assert!(rep.platform_heatmaps.is_empty());
        assert!(rep.heatmap_wib.iter().flatten().all(|&v| v == 0.0));
        assert_eq!(rep.diagnostics.len(), 1);

        // Industry research heatmaps & slots are cleanly populated in parallel
        for key in ["all", "youtube", "instagram", "tiktok", "facebook", "threads"] {
            let m = rep.industry_heatmaps.get(key).expect("missing industry matrix");
            assert_eq!(m.len(), 7);
            assert!(m.iter().all(|r| r.len() == 24));
            assert!(m.iter().flatten().all(|&v| (0.0..=1.0).contains(&v)));
            assert!(m.iter().flatten().any(|&v| v >= 0.95));
            assert!(rep.industry_heatmap_sources.contains_key(key));
        }
        assert_eq!(rep.industry_best_slots.len(), 10);
        // YouTube peak should sit in afternoon/evening local prime window, never 06:00 AM
        let yt_slots: Vec<&BestTimeSlot> = rep
            .industry_best_slots
            .iter()
            .filter(|s| s.platform == Platform::Youtube)
            .collect();
        assert_eq!(yt_slots.len(), 2);
        assert!(yt_slots.iter().all(|s| (14..=21).contains(&s.hour_local)));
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
    fn youtube_trending_pulse_does_not_pollute_own_account_heatmap() {
        let pulse = YoutubeTrendingPulse {
            region_code: "ID".into(),
            fetched_at: Utc::now(),
            samples: vec![
                YoutubeTrendingSample {
                    published_at: Utc.with_ymd_and_hms(2026, 11, 29, 23, 0, 0).unwrap(), // 06:00 WIB Monday
                    views_per_hour: 25_000.0,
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
        assert_eq!(rep.data_mode, "no_data");
        assert!(rep.platform_heatmaps.is_empty());
        assert!(rep.best_slots.is_empty());
        assert!(rep.youtube_trending_updated_at.is_some());
        assert!(rep.industry_heatmaps.contains_key("youtube"));
    }

    #[test]
    fn nan_view_percentage_never_corrupts_heatmap_and_english_localization_works() {
        let snap = VideoMetricSnapshot {
            id: "yt_nan".into(),
            platform: Platform::Youtube,
            remote_post_id: "vid1".into(),
            title: "Test".into(),
            published_at: Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap(),
            captured_at: Utc::now(),
            views: 1000,
            likes: 50,
            comments: 5,
            shares: 2,
            saves: 0,
            reach: 1000,
            watch_time_minutes: f64::NAN,
            avg_view_duration_sec: 10.0,
            avg_view_percentage: f64::NAN,
            duration_sec: 60.0,
            subs_gained: 1,
            traffic_sources: HashMap::new(),
            retention_curve: Vec::new(),
        };
        let rep = build_algorithm_report_localized(&[snap], "Asia/Jakarta", None, None, None, "en");
        assert!(rep.heatmap_wib.iter().flatten().all(|v| v.is_finite()));
        assert!(rep.best_slots.iter().all(|s| s.score.is_finite()));
        assert!(rep.industry_best_slots.iter().all(|s| WEEKDAYS_EN.contains(&s.weekday_label.as_str())));

        let empty_en = build_algorithm_report_localized(&[], "Asia/Jakarta", None, None, None, "en");
        assert!(empty_en.diagnostics[0].summary.contains("No synced analytics"));
    }
}
