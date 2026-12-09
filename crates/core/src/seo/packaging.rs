use super::ai_analysis::resolve_content_is_english;
use crate::config::AppConfig;
use crate::models::{ChapterMarker, ClipPreset, ProjectImport, SeoPackage, TitleScore, VerticalCropMode};
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

pub const YOUTUBE_TAGS_MAX_CHARS: usize = 500;

fn keyword_word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[A-Za-zÀ-ÿ]{4,}").expect("valid static keyword word regex"))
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
    score_title_localized(title, "id")
}

/// Language-aware YouTube title packaging scorer (`ui_language`: `"en"` or `"id"`).
pub fn score_title_localized(title: &str, ui_language: &str) -> TitleScore {
    let en = ui_language.eq_ignore_ascii_case("en");
    let trimmed = title.trim();
    let char_count = trimmed.chars().count();
    let mut score: i32 = 68;
    let mut strengths = Vec::new();
    let mut warnings = Vec::new();

    // 1. Optimal length for YouTube mobile + desktop (42-65 chars)
    let mobile_truncated = char_count > 65;
    if (38..=62).contains(&char_count) {
        score += 14;
        strengths.push(if en {
            "Ideal length (38-62 chars), fully readable on mobile feeds.".into()
        } else {
            "Panjang ideal (38-62 karakter), terbaca utuh di layar HP.".into()
        });
    } else if char_count < 28 {
        score -= 10;
        warnings.push(if en {
            "Title is too short; add specific context to build curiosity.".into()
        } else {
            "Judul terlalu pendek; tambahkan konteks spesifik agar rasa ingin tahu naik.".into()
        });
    } else if char_count > 75 {
        score -= 15;
        warnings.push(if en {
            "Too long (>75 chars); the ending will truncate on mobile home feeds.".into()
        } else {
            "Terlalu panjang (>75 karakter); bagian akhir akan terpotong di beranda HP.".into()
        });
    } else if mobile_truncated {
        score -= 5;
        warnings.push(if en {
            "Slightly over 65 chars; place the strongest hook within the first 50 characters.".into()
        } else {
            "Sedikit di atas 65 karakter; taruh kata kunci terkuat di 50 karakter pertama.".into()
        });
    }

    // 2. Concrete number / specificity
    if trimmed.chars().any(|c| c.is_ascii_digit()) {
        score += 8;
        strengths.push(if en {
            "Includes a concrete number that boosts clicks in Browse/Suggested.".into()
        } else {
            "Memiliki angka konkret yang menaikkan klik di Browse/Suggested.".into()
        });
    }

    // 3. Curiosity / explainer framing (Indonesian & English)
    let lower = trimmed.to_ascii_lowercase();
    let curiosity_markers = [
        "apa yang terjadi",
        "kenapa",
        "mengapa",
        "bagaimana",
        "begini",
        "ternyata",
        "di balik",
        "selama",
        "what happens",
        "why ",
        "how ",
    ];
    if curiosity_markers.iter().any(|m| lower.contains(m)) || trimmed.contains('?') {
        score += 10;
        strengths.push(if en {
            "Contains a clear curiosity hook or question.".into()
        } else {
            "Mengandung pemicu rasa ingin tahu atau pertanyaan yang jelas.".into()
        });
    }

    // 4. Anti-slop cliche template check
    let slop_phrases = [
        "pembahasan lengkap",
        "bedah tuntas",
        "dari awal sampai akhir",
        "everything you need to know",
        "full breakdown",
        "in today's fast-paced world",
        "let's dive in",
        "unlock the",
        "game-changer",
        "rahasia mengejutkan",
        "wajib tahu",
        "wajib tonton",
    ];
    if slop_phrases.iter().any(|p| lower.contains(p)) {
        score -= 12;
        warnings.push(if en {
            "Avoid generic AI/template cliches; use concrete details from the video.".into()
        } else {
            "Hindari frasa klise AI/template generik; pakai poin konkret dari isi video.".into()
        });
    }

    // 5. Anti-ALL-CAPS spam check
    let alpha_chars: Vec<char> = trimmed.chars().filter(|c| c.is_alphabetic()).collect();
    let upper_ratio = if alpha_chars.is_empty() {
        0.0
    } else {
        alpha_chars.iter().filter(|c| c.is_uppercase()).count() as f64 / alpha_chars.len() as f64
    };
    if upper_ratio > 0.65 && alpha_chars.len() > 10 {
        score -= 12;
        warnings.push(if en {
            "Too many ALL CAPS letters; tone down for credibility and readability.".into()
        } else {
            "Terlalu banyak HURUF KAPITAL; turunkan agar terlihat kredibel dan bukan spam.".into()
        });
    }

    if trimmed.contains("!!!") || trimmed.contains("???") {
        score -= 8;
        warnings.push(if en {
            "Avoid repeated exclamation or question marks (!!!/???).".into()
        } else {
            "Hindari tanda seru/tanya berulang (!!!/???).".into()
        });
    }

    if char_count > 100 {
        score -= 25;
        warnings.push(if en {
            "Exceeds YouTube's official 100-character title limit.".into()
        } else {
            "Melebihi batas resmi YouTube (maks 100 karakter).".into()
        });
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

pub(super) fn is_generic_filename_label(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return true;
    }
    let alnum_count = trimmed.chars().filter(|c| c.is_alphanumeric()).count();
    let digit_count = trimmed.chars().filter(|c| c.is_ascii_digit()).count();
    if alnum_count == 0 || digit_count * 2 > alnum_count {
        return true;
    }
    const GENERIC_TOKENS: &[&str] = &[
        "vid", "video", "img", "image", "mov", "dsc", "pxl", "rec", "record", "recording",
        "screen", "screencast", "clip", "cut", "untitled", "final", "draft", "export", "render",
        "rendered", "output", "master", "share", "episode", "ep", "part", "pt", "fix", "fixed",
        "edit", "edited", "new", "copy", "raw", "test", "sample", "audio", "mp4", "mkv", "mov",
    ];
    const CAM_PREFIXES: &[&str] = &["vid", "img", "mov", "dsc", "pxl", "rec", "clip", "ep"];
    let tokens: Vec<String> = trimmed
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();
    if tokens.is_empty() {
        return true;
    }
    tokens.iter().all(|tok| {
        if GENERIC_TOKENS.contains(&tok.as_str()) {
            return true;
        }
        if tok.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
        if let Some(rest) = tok.strip_prefix('v') {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
        CAM_PREFIXES.iter().any(|pref| {
            tok.strip_prefix(pref)
                .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
        })
    })
}

fn is_placeholder_chapter_title(title: &str) -> bool {
    let lower = title.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "" | "pembukaan" | "intro" | "introduction" | "opening" | "penutup" | "outro"
    )
}

fn truncate_clean_phrase(text: &str, max_chars: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= max_chars {
        return normalized
            .trim_matches(|c: char| c == ',' || c == ';' || c == ':' || c.is_whitespace())
            .to_string();
    }
    let mut out = String::new();
    for word in normalized.split_whitespace() {
        let next_len = out.chars().count() + if out.is_empty() { 0 } else { 1 } + word.chars().count();
        if next_len > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    let clean = out
        .trim_matches(|c: char| c == ',' || c == ';' || c == ':' || c.is_whitespace())
        .to_string();
    if clean.is_empty() {
        normalized.chars().take(max_chars).collect()
    } else {
        clean
    }
}

fn extract_substantive_sentences(narration: &str) -> Vec<String> {
    const GREETINGS: &[&str] = &[
        "halo",
        "hai",
        "hello",
        "hi ",
        "hey ",
        "selamat datang",
        "welcome",
        "oke guys",
        "ok guys",
        "apa kabar",
        "good morning",
        "assalamualaikum",
    ];
    const LEAD_FILLERS: &[&str] = &[
        "jadi, ", "jadi ", "nah, ", "nah ", "oke jadi ", "so, ", "so ", "well, ", "alright, ",
    ];

    let mut out = Vec::new();
    for raw_seg in narration.split(['.', '?', '!', '\n']) {
        let mut clean = raw_seg.split_whitespace().collect::<Vec<_>>().join(" ");
        if clean.is_empty() {
            continue;
        }
        let lower = clean.to_ascii_lowercase();
        let word_count = clean.split_whitespace().count();
        if word_count <= 7 && GREETINGS.iter().any(|g| lower.starts_with(g)) {
            continue;
        }
        for prefix in LEAD_FILLERS {
            if clean.to_ascii_lowercase().starts_with(prefix) && clean.split_whitespace().count() > 5 {
                clean = clean.chars().skip(prefix.chars().count()).collect::<String>().trim().to_string();
                break;
            }
        }
        if clean.split_whitespace().count() >= 4 {
            out.push(clean);
            if out.len() >= 4 {
                break;
            }
        }
    }
    out
}

/// Generates a clean offline metadata baseline from spoken narration/chapters first,
/// falling back gracefully without AI slop clichés or raw camera filenames.
pub fn generate_seo_package(project: &ProjectImport, cfg: &AppConfig) -> SeoPackage {
    let topic = project.name.trim();
    let is_en = resolve_content_is_english(cfg);
    let sentences = extract_substantive_sentences(&project.narration_text);
    let meaningful_chaps: Vec<String> = project
        .chapters
        .iter()
        .map(|c| c.title.trim())
        .filter(|t| !is_placeholder_chapter_title(t))
        .map(|t| truncate_clean_phrase(t, 62))
        .filter(|t| !t.is_empty())
        .collect();

    let clean_topic = if is_generic_filename_label(topic) {
        String::new()
    } else {
        truncate_clean_phrase(topic, 58)
    };

    let primary_headline = sentences
        .first()
        .map(|s| truncate_clean_phrase(s, 62))
        .filter(|s| !s.is_empty())
        .or_else(|| meaningful_chaps.first().cloned())
        .or_else(|| (!clean_topic.is_empty()).then_some(clean_topic.clone()))
        .unwrap_or_else(|| {
            if is_en {
                "Video Draft".to_string()
            } else {
                "Draf Video".to_string()
            }
        });

    let mut raw_candidates = vec![primary_headline.clone()];
    if let Some(second_sentence) = sentences.get(1) {
        let s2 = truncate_clean_phrase(second_sentence, 62);
        if !s2.is_empty() && s2 != primary_headline {
            raw_candidates.push(s2);
        }
    }
    if let Some(ch_title) = meaningful_chaps.iter().find(|t| **t != primary_headline) {
        raw_candidates.push(ch_title.clone());
    }
    if !clean_topic.is_empty() && raw_candidates.len() < 3 && clean_topic != primary_headline {
        raw_candidates.push(clean_topic.clone());
    }
    if raw_candidates.len() < 2 {
        raw_candidates.push(if is_en {
            format!("{primary_headline} (Key Takeaways)")
        } else {
            format!("{primary_headline} (Poin Utama)")
        });
    }

    let mut title_variants: Vec<TitleScore> = raw_candidates.iter().map(|t| score_title(t)).collect();
    title_variants.sort_by_key(|t| std::cmp::Reverse(t.score));

    let primary_title = title_variants
        .first()
        .map(|t| t.title.clone())
        .unwrap_or_else(|| primary_headline.clone());

    let chapters_text = build_chapters_block(&project.chapters);
    let hook_summary = if !sentences.is_empty() {
        let joined = sentences.iter().take(2).cloned().collect::<Vec<_>>().join(". ");
        truncate_on_word_boundary(&joined, 280)
    } else {
        project
            .narration_text
            .split("\n\n")
            .next()
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty())
            .map(|s| truncate_on_word_boundary(&s, 280))
            .unwrap_or_else(|| {
                if !meaningful_chaps.is_empty() {
                    let chap_list = meaningful_chaps.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
                    if is_en {
                        format!("Topics covered: {chap_list}.")
                    } else {
                        format!("Topik yang dibahas: {chap_list}.")
                    }
                } else if is_en {
                    format!("Summary of {primary_title}.")
                } else {
                    format!("Ringkasan topik {primary_title}.")
                }
            })
    };

    let mut keywords = extract_keywords(topic, &project.narration_text, &project.chapters);
    for raw_tag in cfg.brand_default_tags.split(',') {
        let tag = raw_tag.trim();
        if !tag.is_empty() {
            keywords.push(tag.to_string());
        }
    }
    let youtube_tags = trim_youtube_tags(keywords.clone());
    let youtube_tags_char_count = youtube_tags_char_count(&youtube_tags);

    let hashtags: Vec<String> = youtube_tags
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

    let chapters_section = if chapters_text.trim().is_empty() {
        String::new()
    } else if is_en {
        format!("\n\nChapters:\n{chapters_text}")
    } else {
        format!("\n\nDaftar Bab:\n{chapters_text}")
    };

    let youtube_description = format!(
        "{hook_summary}{chapters_section}{footer_section}\n\n{}",
        hashtags.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
    );

    let short_cta = if cfg.brand_short_cta.trim().is_empty() {
        if is_en {
            "Save this clip or check the full video on YouTube.".to_string()
        } else {
            "Simpan jika bermanfaat, versi lengkapnya ada di YouTube.".to_string()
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
            "{primary_title} | Full version on YouTube. {}",
            hashtags.join(" ")
        )
    } else {
        format!(
            "{primary_title} | Versi lengkap di YouTube. {}",
            hashtags.join(" ")
        )
    };

    let facebook_caption = if is_en {
        format!(
            "{primary_title}\n\n\
            {hook_summary}\n\n\
            What stood out most in this video? Share your take below.\n\n\
            {}",
            hashtags.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
        )
    } else {
        format!(
            "{primary_title}\n\n\
            {hook_summary}\n\n\
            Poin mana yang menurutmu paling menarik dari bagian ini?\n\n\
            {}",
            hashtags.iter().take(3).cloned().collect::<Vec<_>>().join(" ")
        )
    };

    let threads_hook = truncate_on_word_boundary(&hook_summary, 240);
    let threads_question = if is_en {
        "Have you run into this too?"
    } else {
        "Pernah mengalami hal yang sama juga?"
    };
    let threads_post: String = format!("{primary_title}\n\n{threads_hook}\n\n{threads_question}")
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
        shorts_title: None,
        shorts_description: None,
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
        "tanpa", "ketika", "membuat", "terjadi", "bagian", "dapat", "mungkin", "orang", "tetapi",
        "jangan", "sampai", "mulai", "hampir", "sendiri", "sama", "lain", "bahkan", "sering",
        "sebenarnya", "sedikit", "merasa", "halo", "guys", "kalau", "kalo", "gitu", "gini", "banget",
        "semua", "this", "that", "with", "from", "your", "about", "what", "when", "where", "which",
        "there", "their", "they", "have", "will", "would", "could", "just", "like", "really",
        "video", "pembukaan", "intro",
    ]
    .into_iter()
    .collect();

    // Score frequent domain words from narration + non-placeholder chapters first.
    let mut freq: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let chap_text = chapters
        .iter()
        .map(|c| c.title.as_str())
        .filter(|t| !is_placeholder_chapter_title(t))
        .collect::<Vec<_>>()
        .join(" ");
    let combined = format!("{chap_text} {narration}");
    for m in keyword_word_re().find_iter(&combined) {
        let w = m.as_str().to_ascii_lowercase();
        if !stopwords.contains(w.as_str()) {
            *freq.entry(w).or_insert(0) += 1;
        }
    }
    let mut ranked: Vec<(String, usize)> = freq.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut tags: Vec<String> = ranked.into_iter().take(12).map(|(w, _)| w).collect();
    if !is_generic_filename_label(topic) {
        let topic_lower = topic.trim().to_ascii_lowercase();
        if !topic_lower.is_empty() && !tags.iter().any(|t| t == &topic_lower) {
            tags.push(topic_lower);
        }
    }

    tags
}
