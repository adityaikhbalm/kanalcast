use crate::config::AppConfig;
use crate::error::Result;
use crate::models::{TrendFormatBreakdown, TrendRadarReport, TrendingVideo};
use crate::platforms::youtube::YoutubeClient;
use crate::seo::call_llm_text;
use chrono::{Timelike, Utc};
use chrono_tz::Tz;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

fn trend_word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\p{L}\p{N}]{2,}").expect("valid static trend word regex"))
}

const STOPWORDS: &[&str] = &[
    "yang", "dengan", "untuk", "dari", "pada", "dalam", "akan", "tidak", "bisa", "cara", "ini",
    "itu", "dan", "atau", "di", "ke", "yg", "ya", "ga", "video", "official", "full", "episode",
    "part", "shorts", "with", "from", "that", "this", "have", "what", "when", "your", "about",
    "into", "more", "best", "the", "and", "for", "you", "are", "to", "in", "of", "on", "is",
    "it", "vs", "by", "at", "my", "we", "no", "2025", "2026",
];

/// Fetches live YouTube `mostPopular` videos for `region_code` & optional `category_id`
/// and computes realtime format dominance (Shorts vs Long-Form), view velocity, keywords,
/// and publish-hour distribution in the creator's local timezone.
pub async fn fetch_trend_radar(
    cfg: &AppConfig,
    region_code: &str,
    category_id: Option<&str>,
    max_results: usize,
) -> Result<TrendRadarReport> {
    let region = sanitize_region_code(region_code);
    let cat_clean = category_id
        .map(str::trim)
        .filter(|c| !c.is_empty() && *c != "0" && c.chars().all(|ch| ch.is_ascii_digit()));

    let yt = YoutubeClient::from_config_async(cfg).await?;
    let (videos, source) = yt
        .fetch_trending_videos_with_source(&region, cat_clean, max_results.clamp(10, 50))
        .await?;

    let tz: Tz = cfg.timezone.parse().unwrap_or(chrono_tz::Asia::Jakarta);
    let breakdown = summarize_trends(&videos, tz);

    Ok(TrendRadarReport {
        region_code: region,
        category_id: cat_clean.unwrap_or("0").to_string(),
        fetched_at: Utc::now(),
        source,
        breakdown,
        videos,
        ai_insight: None,
    })
}

/// Computes aggregate format & topic insights from live trending video snapshots.
pub fn summarize_trends(videos: &[TrendingVideo], tz: Tz) -> TrendFormatBreakdown {
    let total = videos.len();
    if total == 0 {
        return TrendFormatBreakdown::default();
    }

    let mut shorts_count = 0usize;
    let mut longform_count = 0usize;
    let mut short_dur_sum = 0.0_f64;
    let mut long_dur_sum = 0.0_f64;
    let mut vph_sum = 0.0_f64;
    let mut keyword_counts: HashMap<String, usize> = HashMap::new();
    let mut hour_counts: HashMap<u8, usize> = HashMap::new();
    let stops: HashSet<&str> = STOPWORDS.iter().copied().collect();

    for v in videos {
        if v.is_short {
            shorts_count += 1;
            short_dur_sum += v.duration_sec;
        } else {
            longform_count += 1;
            long_dur_sum += v.duration_sec;
        }
        vph_sum += v.views_per_hour;

        let local_hour = v.published_at.with_timezone(&tz).hour() as u8;
        *hour_counts.entry(local_hour).or_insert(0) += 1;

        let mut seen_in_video = HashSet::new();
        for text in std::iter::once(v.title.as_str()).chain(v.tags.iter().map(String::as_str)) {
            for m in trend_word_re().find_iter(text) {
                let w = m.as_str().to_lowercase();
                if !stops.contains(w.as_str()) && seen_in_video.insert(w.clone()) {
                    *keyword_counts.entry(w).or_insert(0) += 1;
                }
            }
        }
    }

    let mut top_keywords: Vec<(String, usize)> = keyword_counts.into_iter().collect();
    top_keywords.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_keywords.truncate(12);

    let mut peak_publish_hours: Vec<(u8, usize)> = hour_counts.into_iter().collect();
    peak_publish_hours.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    peak_publish_hours.truncate(5);

    TrendFormatBreakdown {
        total_videos: total,
        shorts_count,
        longform_count,
        shorts_share_pct: ((shorts_count as f64 / total as f64) * 1000.0).round() / 10.0,
        avg_short_duration_sec: if shorts_count > 0 {
            (short_dur_sum / shorts_count as f64).round()
        } else {
            0.0
        },
        avg_long_duration_sec: if longform_count > 0 {
            (long_dur_sum / longform_count as f64).round()
        } else {
            0.0
        },
        avg_views_per_hour: (vph_sum / total as f64).round(),
        top_keywords,
        peak_publish_hours,
    }
}

/// Uses the user's configured LLM + brand style to synthesize actionable content ideas
/// and winning format patterns from the live Trend Radar snapshot.
pub async fn analyze_trends_with_ai(
    report: &TrendRadarReport,
    cfg: &AppConfig,
) -> Result<String> {
    let lang_hint = if cfg.ui_language.eq_ignore_ascii_case("en") {
        "Respond in crisp, practical English."
    } else {
        "Jawab dalam Bahasa Indonesia yang jernih, praktis, tanpa basa-basi dan tanpa em dash."
    };
    let brand_note = if cfg.brand_ai_instructions.trim().is_empty() {
        String::new()
    } else {
        format!("\nCreator brand tone: {}", cfg.brand_ai_instructions.trim())
    };

    let sample_lines: Vec<String> = report
        .videos
        .iter()
        .take(15)
        .enumerate()
        .map(|(i, v)| {
            format!(
                "{}. [{} | {:.0}s | {} views | {:.0}/hr] {} ({})",
                i + 1,
                if v.is_short { "SHORTS" } else { "LONG" },
                v.duration_sec,
                v.views,
                v.views_per_hour,
                v.title,
                v.channel_title
            )
        })
        .collect();

    let system = "You are a data-driven YouTube & short-form video strategist. Analyze live trending charts and return concise, immediately usable pattern insights and content angles.";
    let prompt = format!(
        "{lang_hint}{brand_note}\n\
         Region: {} | Category ID: {} | Shorts share: {:.1}% ({} Shorts vs {} Long-Form)\n\
         Top trending videos right now:\n{}\n\n\
         Provide:\n\
         1. Dominant format & pacing pattern right now (2-3 bullets)\n\
         2. Winning hook & title patterns observed in top velocity videos (2-3 bullets)\n\
         3. 3 concrete video + Shorts ideas adapted to this trend.",
        report.region_code,
        report.category_id,
        report.breakdown.shorts_share_pct,
        report.breakdown.shorts_count,
        report.breakdown.longform_count,
        sample_lines.join("\n")
    );

    call_llm_text(cfg, system, &prompt).await
}

pub fn sanitize_region_code(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .take(2)
        .collect::<String>()
        .to_ascii_uppercase();
    if clean.len() == 2 {
        clean
    } else {
        "ID".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarize_trends_computes_shorts_share_and_keywords() {
        let now = Utc::now();
        let vids = vec![
            TrendingVideo {
                video_id: "a".into(),
                title: "Eksperimen Roket Mini 60 Detik".into(),
                channel_title: "SainsLab".into(),
                published_at: now,
                duration_sec: 48.0,
                is_short: true,
                views: 120_000,
                likes: 8_000,
                comments: 400,
                views_per_hour: 12_000.0,
                engagement_rate: 7.0,
                category_id: "28".into(),
                thumbnail_url: String::new(),
                tags: vec![],
            },
            TrendingVideo {
                video_id: "b".into(),
                title: "Mengapa Roket Tidak Jatuh ke Bumi".into(),
                channel_title: "Science Lab".into(),
                published_at: now,
                duration_sec: 540.0,
                is_short: false,
                views: 240_000,
                likes: 14_000,
                comments: 900,
                views_per_hour: 8_000.0,
                engagement_rate: 6.2,
                category_id: "27".into(),
                thumbnail_url: String::new(),
                tags: vec![],
            },
        ];
        let b = summarize_trends(&vids, chrono_tz::Asia::Jakarta);
        assert_eq!(b.total_videos, 2);
        assert_eq!(b.shorts_count, 1);
        assert_eq!(b.longform_count, 1);
        assert!((b.shorts_share_pct - 50.0).abs() < 0.01);
        assert_eq!(b.top_keywords[0].0, "roket");
        assert_eq!(b.top_keywords[0].1, 2);
    }
}
