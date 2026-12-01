use crate::config::AppConfig;
use crate::models::{ChapterMarker, ClipPreset, ProjectImport, SeoPackage, TitleScore, VerticalCropMode};
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

pub const YOUTUBE_TAGS_MAX_CHARS: usize = 500;

fn keyword_word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[A-Za-zÀ-ÿ]{4,}").unwrap())
}

pub fn suggest_clips(chapters: &[ChapterMarker], total_dur: f64) -> Vec<ClipPreset> {
    let mut clips = Vec::new();

    // 1. Opening Hook clip (<= 45s, ideal for Reels/TikTok/Shorts completion rate)
    let hook_end = chapters
        .first()
        .map(|c| c.end_sec.clamp(18.0, 48.0))
        .unwrap_or(35.0)
        .min(total_dur);
    if hook_end >= 5.0 {
        clips.push(ClipPreset {
            id: "clip-hook".into(),
            label: "Clip 1: Opening Hook".into(),
            start_sec: 0.0,
            end_sec: hook_end,
            crop_mode: VerticalCropMode::PadBlur,
            reason: "Opening premise & visual hook; high 3-second retention potential.".into(),
            score: Some(82),
            ..ClipPreset::default()
        });
    }

    // 2. Mid-episode high-curiosity peak (typically ~35%-65% through the video)
    if let Some(mid) = chapters
        .iter()
        .find(|c| c.start_sec >= total_dur * 0.30 && c.end_sec - c.start_sec <= 65.0)
    {
        let end = (mid.start_sec + 45.0).min(mid.end_sec).min(total_dur);
        if end - mid.start_sec >= 12.0 {
            clips.push(ClipPreset {
                id: "clip-peak".into(),
                label: format!("Clip 2: {}", mid.title),
                start_sec: mid.start_sec,
                end_sec: end,
                crop_mode: VerticalCropMode::PadBlur,
                reason: "Core insight standalone enough to drive saves & shares.".into(),
                score: Some(78),
                ..ClipPreset::default()
            });
        }
    }

    // 3. Climax / Takeaway clip (~70%+ through the video)
    if let Some(late) = chapters
        .iter()
        .rev()
        .find(|c| c.start_sec >= total_dur * 0.65 && c.end_sec - c.start_sec >= 15.0)
    {
        let end = (late.start_sec + 45.0).min(late.end_sec).min(total_dur);
        if end - late.start_sec >= 12.0 {
            clips.push(ClipPreset {
                id: "clip-takeaway".into(),
                label: format!("Clip 3: {}", late.title),
                start_sec: late.start_sec,
                end_sec: end,
                crop_mode: VerticalCropMode::PadSolid,
                reason: "High-impact climax & takeaway; converts short-form viewers to full YouTube video.".into(),
                score: Some(76),
                ..ClipPreset::default()
            });
        }
    }

    clips
}

/// Formats `MM:SS` or `H:MM:SS` chapter timestamp according to YouTube's official rules
/// (first timestamp strictly `00:00`, monotonically increasing, >= 10 seconds apart).
pub fn format_youtube_timestamp(sec: f64) -> String {
    let total = sec.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn build_chapters_block(chapters: &[ChapterMarker]) -> String {
    let mut lines = Vec::new();
    let mut last_sec: i64 = -100;
    for (idx, chap) in chapters.iter().enumerate() {
        let s = if idx == 0 {
            0
        } else {
            chap.start_sec.round() as i64
        };
        if idx > 0 && s - last_sec < 10 {
            continue;
        }
        lines.push(format!(
            "{} {}",
            format_youtube_timestamp(s as f64),
            chap.title
        ));
        last_sec = s;
    }
    lines.join("\n")
}

/// Generates clean `.srt` captions by pacing narration sentences across each chapter window.
pub fn build_srt_from_chapters(chapters: &[ChapterMarker]) -> String {
    let mut entries = Vec::new();
    let mut counter = 1usize;

    for chap in chapters {
        let Some(ref text) = chap.narration_excerpt else {
            continue;
        };
        let sentences: Vec<&str> = text
            .split(['.', '?', '!'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if sentences.is_empty() {
            continue;
        }

        let total_chars: usize = sentences.iter().map(|s| s.chars().count().max(1)).sum();
        let span = (chap.end_sec - chap.start_sec).max(0.5);
        let chap_end = chap.start_sec + span;
        let min_cue = (span / sentences.len() as f64).clamp(0.2, 1.2);
        let mut cursor = chap.start_sec;

        for (idx, sentence) in sentences.iter().enumerate() {
            if cursor >= chap_end - 0.05 {
                break;
            }
            let remaining_sentences = (sentences.len() - idx) as f64;
            let remaining_span = (chap_end - cursor).max(0.1);
            let weight = sentence.chars().count().max(1) as f64 / total_chars as f64;
            let target_dur = (span * weight).max(min_cue);
            let end = if idx + 1 == sentences.len() {
                chap_end
            } else {
                let max_end = chap_end - (remaining_sentences - 1.0) * 0.15;
                (cursor + target_dur)
                    .min(max_end.max(cursor + remaining_span / remaining_sentences))
                    .min(chap_end)
            };
            entries.push(format!(
                "{counter}\n{} --> {}\n{}\n",
                format_srt_time(cursor),
                format_srt_time(end),
                wrap_caption_line(sentence, 42)
            ));
            counter += 1;
            cursor = end;
        }
    }

    entries.join("\n")
}

pub(super) fn format_srt_time(sec: f64) -> String {
    let ms_total = (sec.max(0.0) * 1000.0).round() as u64;
    let h = ms_total / 3_600_000;
    let m = (ms_total % 3_600_000) / 60_000;
    let s = (ms_total % 60_000) / 1_000;
    let ms = ms_total % 1_000;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

fn wrap_caption_line(sentence: &str, max_width: usize) -> String {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in sentence.split_whitespace() {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > max_width {
            lines.push(current);
            current = word.to_string();
        } else {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines.join("\n")
}

/// Evaluates YouTube title packaging quality (CTR readability, length, hook strength, anti-clickbait).
pub fn score_title(title: &str) -> TitleScore {
    let trimmed = title.trim();
    let char_count = trimmed.chars().count();
    let mut score: i32 = 68;
    let mut strengths = Vec::new();
    let mut warnings = Vec::new();

    // 1. Optimal length for YouTube mobile + desktop (42-65 chars)
    let mobile_truncated = char_count > 65;
    if (38..=62).contains(&char_count) {
        score += 14;
        strengths.push("Panjang ideal (38-62 karakter), terbaca utuh di layar HP.".into());
    } else if char_count < 28 {
        score -= 10;
        warnings.push("Judul terlalu pendek; tambahkan konteks spesifik agar rasa ingin tahu naik.".into());
    } else if char_count > 75 {
        score -= 15;
        warnings.push("Terlalu panjang (>75 karakter); bagian akhir akan terpotong di beranda HP.".into());
    } else if mobile_truncated {
        score -= 5;
        warnings.push("Sedikit di atas 65 karakter; taruh kata kunci terkuat di 50 karakter pertama.".into());
    }

    // 2. Concrete number / specificity
    if trimmed.chars().any(|c| c.is_ascii_digit()) {
        score += 8;
        strengths.push("Memiliki angka konkret yang menaikkan klik di Browse/Suggested.".into());
    }

    // 3. Curiosity / explainer framing (Indonesian & English)
    let lower = trimmed.to_ascii_lowercase();
    let curiosity_markers = [
        "apa yang terjadi",
        "kenapa",
        "mengapa",
        "fakta",
        "ternyata",
        "di balik",
        "begini",
        "selama",
        "jam",
        "otak",
        "tubuh",
        "rahasia",
        "what happens",
        "why ",
        "how ",
    ];
    if curiosity_markers.iter().any(|m| lower.contains(m)) {
        score += 10;
        strengths.push("Mengandung pemicu rasa ingin tahu / framing edukatif yang jelas.".into());
    }

    // 4. Anti-slop / anti-ALL-CAPS spam check
    let alpha_chars: Vec<char> = trimmed.chars().filter(|c| c.is_alphabetic()).collect();
    let upper_ratio = if alpha_chars.is_empty() {
        0.0
    } else {
        alpha_chars.iter().filter(|c| c.is_uppercase()).count() as f64 / alpha_chars.len() as f64
    };
    if upper_ratio > 0.65 && alpha_chars.len() > 10 {
        score -= 12;
        warnings.push("Terlalu banyak HURUF KAPITAL; turunkan agar terlihat kredibel dan bukan spam.".into());
    }

    if trimmed.contains("!!!") || trimmed.contains("???") {
        score -= 8;
        warnings.push("Hindari tanda seru/tanya berulang (!!!/???).".into());
    }

    if char_count > 100 {
        score -= 25;
        warnings.push("Melebihi batas resmi YouTube (maks 100 karakter).".into());
    }

    TitleScore {
        title: trimmed.to_string(),
        score: score.clamp(10, 100) as u8,
        char_count,
        mobile_truncated,
        strengths,
        warnings,
    }
}

/// Computes YouTube's official tag budget (tags with spaces are wrapped in quotes, adding +2 chars).
pub fn youtube_tags_char_count(tags: &[String]) -> usize {
    tags.iter()
        .map(|t| {
            let trimmed = t.trim();
            trimmed.chars().count() + if trimmed.contains(' ') { 2 } else { 0 }
        })
        .sum::<usize>()
        + tags.len().saturating_sub(1)
}

pub fn trim_youtube_tags(tags: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tag in tags {
        let clean = tag.trim().to_string();
        if clean.is_empty() {
            continue;
        }
        let key = clean.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let mut candidate = out.clone();
        candidate.push(clean.clone());
        if youtube_tags_char_count(&candidate) <= YOUTUBE_TAGS_MAX_CHARS {
            out.push(clean);
        }
    }
    out
}

/// Generates a complete, algorithm-aligned metadata package for YouTube, Instagram Reels,
/// TikTok, Facebook, and Threads directly from a `ProjectImport` without requiring any external API.
pub fn generate_seo_package(project: &ProjectImport, cfg: &AppConfig) -> SeoPackage {
    let topic = project.name.trim();
    let is_en = cfg.default_language.eq_ignore_ascii_case("en")
        || cfg.ui_language.eq_ignore_ascii_case("en");
    let candidates = if is_en {
        [
            format!("{topic}: Everything You Need to Know"),
            format!("Why {topic} Actually Matters (Full Breakdown)"),
            format!("{topic} Explained Step by Step"),
        ]
    } else {
        [
            format!("{topic}: Pembahasan Lengkap & Poin Pentingnya"),
            format!("Kenapa {topic} Penting? Fakta & Penjelasan Jelas"),
            format!("Bedah Tuntas {topic} dari Awal sampai Akhir"),
        ]
    };
    let mut title_variants: Vec<TitleScore> = candidates.iter().map(|t| score_title(t)).collect();
    title_variants.sort_by_key(|t| std::cmp::Reverse(t.score));

    let primary_title = title_variants
        .first()
        .map(|t| t.title.clone())
        .unwrap_or_else(|| topic.to_string());

    let chapters_text = build_chapters_block(&project.chapters);
    let hook_summary = project
        .narration_text
        .split("\n\n")
        .next()
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if is_en {
                format!("A clear, structured walkthrough of {topic} from start to finish.")
            } else {
                format!("Pembahasan runtut tentang {topic} lengkap dengan poin penting dari awal hingga akhir.")
            }
        });

    let mut keywords = extract_keywords(topic, &project.narration_text, &project.chapters);
    for raw_tag in cfg.brand_default_tags.split(',') {
        let tag = raw_tag.trim();
        if !tag.is_empty() {
            keywords.push(tag.to_string());
        }
    }
    let youtube_tags = trim_youtube_tags(keywords.clone());
    let youtube_tags_char_count = youtube_tags_char_count(&youtube_tags);

    let hashtags: Vec<String> = keywords
        .iter()
        .take(5)
        .map(|k| format!("#{}", k.replace([' ', '-'], "")))
        .collect();

    let footer_block = cfg.brand_youtube_footer.trim().to_string();
    let footer_section = if footer_block.is_empty() {
        String::new()
    } else {
        format!("\n\n{footer_block}")
    };

    let youtube_description = if is_en {
        format!(
            "{hook_summary}\n\n\
            Chapters:\n\
            {chapters_text}{footer_section}\n\n\
            {}",
            hashtags.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
        )
    } else {
        format!(
            "{hook_summary}\n\n\
            Daftar Bab:\n\
            {chapters_text}{footer_section}\n\n\
            {}",
            hashtags.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
        )
    };

    let short_cta = if cfg.brand_short_cta.trim().is_empty() {
        if is_en {
            "Save this for later and watch the full breakdown on YouTube.".to_string()
        } else {
            "Simpan (Save) biar tidak lupa, dan tonton versi lengkapnya di YouTube.".to_string()
        }
    } else {
        cfg.brand_short_cta.trim().to_string()
    };

    let instagram_caption = format!(
        "{primary_title}\n\n\
        {hook_summary}\n\n\
        {short_cta}\n\n\
        {}",
        hashtags.join(" ")
    );

    let tiktok_caption = if is_en {
        format!(
            "{primary_title} | full video on YouTube. {}",
            hashtags.join(" ")
        )
    } else {
        format!(
            "{primary_title} | versi lengkap di YouTube. {}",
            hashtags.join(" ")
        )
    };

    let facebook_caption = if is_en {
        format!(
            "{primary_title}\n\n\
            {hook_summary}\n\n\
            What part stood out most to you? Drop your thoughts below.\n\n\
            {}",
            hashtags.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
        )
    } else {
        format!(
            "{primary_title}\n\n\
            {hook_summary}\n\n\
            Bagian mana yang paling relevan menurutmu? Tulis di komentar.\n\n\
            {}",
            hashtags.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
        )
    };

    let threads_hook = truncate_on_word_boundary(&hook_summary, 240);
    let threads_post: String = format!(
        "{primary_title}\n\n\
        {threads_hook}\n\n\
        Pernah mengalami ini juga? Cerita singkat di balasan."
    )
    .chars()
    .take(480)
    .collect();

    let srt_subtitles = build_srt_from_chapters(&project.chapters);

    SeoPackage {
        primary_title,
        title_variants,
        youtube_description,
        youtube_tags,
        youtube_tags_char_count,
        youtube_category_id: cfg.youtube_default_category_id.clone(),
        default_language: cfg.default_language.clone(),
        instagram_caption,
        tiktok_caption,
        facebook_caption,
        threads_post,
        hashtags,
        srt_subtitles,
        chapters: Some(project.chapters.clone()),
    }
}

pub(super) fn truncate_on_word_boundary(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out = String::new();
    for word in text.split_whitespace() {
        let next_len = out.chars().count() + if out.is_empty() { 0 } else { 1 } + word.chars().count();
        if next_len > max_chars.saturating_sub(3) {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_empty() {
        text.chars().take(max_chars).collect()
    } else {
        format!("{out}...")
    }
}

fn extract_keywords(topic: &str, narration: &str, chapters: &[ChapterMarker]) -> Vec<String> {
    let stopwords: HashSet<&str> = [
        "yang", "dan", "di", "ke", "dari", "pada", "untuk", "dengan", "atau", "ini", "itu",
        "adalah", "tidak", "bisa", "akan", "saat", "jika", "kamu", "kita", "mereka", "dalam",
        "lebih", "juga", "tapi", "karena", "bukan", "hanya", "jadi", "oleh", "sebagai", "sudah",
        "belum", "masih", "sangat", "cukup", "seperti", "antara", "setelah", "sebelum", "tetap",
        "tanpa", "ketika", "membuat", "terjadi", "bagian", "jam", "dapat", "mungkin", "orang",
        "tetapi", "jangan", "hati", "malam", "pagi", "siang", "sampai", "mulai", "hampir",
        "sendiri", "sama", "lain", "bahkan", "sering", "sebenarnya", "sedikit", "merasa",
    ]
    .into_iter()
    .collect();

    let mut tags = Vec::new();
    let topic_lower = topic.to_ascii_lowercase();
    if !topic_lower.is_empty() {
        tags.push(topic_lower.clone());
        tags.push(format!("efek {topic_lower}"));
        tags.push(format!("fakta {topic_lower}"));
    }

    // Score frequent domain words from narration + chapter titles.
    let mut freq: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let combined = format!(
        "{} {}",
        chapters
            .iter()
            .map(|c| c.title.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        narration
    );
    for m in keyword_word_re().find_iter(&combined) {
        let w = m.as_str().to_ascii_lowercase();
        if !stopwords.contains(w.as_str()) {
            *freq.entry(w).or_insert(0) += 1;
        }
    }
    let mut ranked: Vec<(String, usize)> = freq.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    for (w, _) in ranked.into_iter().take(12) {
        tags.push(w);
    }

    tags
}
