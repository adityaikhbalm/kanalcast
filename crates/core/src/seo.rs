use crate::config::{AppConfig, SecretStore};
use crate::error::{KanalCastError, Result};
use crate::http::{api_client, error_snippet, validate_outbound_api_base_url};
use crate::media::MediaEngine;
use crate::models::{
    AudioPeak, ChapterMarker, ClipPreset, MontagePlan, MontageSegment, ProjectImport, SeoPackage,
    TitleScore, VerticalCropMode,
};
use chrono::Utc;
use regex::Regex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use uuid::Uuid;

pub const YOUTUBE_TAGS_MAX_CHARS: usize = 500;

fn intro_pad_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"INTRO_HEAD_PAD_F\s*=\s*(\d+)").unwrap())
}

fn transition_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#""(\d+_\d+)"\s*:\s*\{[^}]*"tail_pad_f"\s*:\s*(\d+)[^}]*"hold_dark_f"\s*:\s*(\d+)[^}]*"head_pad_f"\s*:\s*(\d+)"#,
        )
        .unwrap()
    })
}

fn part_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^part\s+\d+\s*[-–:]\s*").unwrap())
}

fn explainer_parens_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s*\(3D Explainer\)").unwrap())
}

fn keyword_word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[A-Za-zÀ-ÿ]{4,}").unwrap())
}

/// Imports either a structured episode project (such as Raea `parts_manifest.json` + `content/` +
/// `out_final/*MASTER.mp4`) or any generic folder/video file into a unified `ProjectImport`.
pub fn import_project(path: &Path, cfg: &AppConfig) -> Result<ProjectImport> {
    if !path.exists() {
        return Err(KanalCastError::Validation(format!(
            "Path does not exist: {}",
            path.display()
        )));
    }

    let media = MediaEngine::from_config(cfg);

    if path.is_file() {
        let probe = media.probe(path).ok();
        let dur = probe.as_ref().map(|p| p.duration_sec).unwrap_or(60.0);
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled Video")
            .replace('_', " ");
        let root_dir = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let chapters = vec![ChapterMarker {
            index: 1,
            start_sec: 0.0,
            end_sec: dur,
            title: "Pembukaan".into(),
            narration_excerpt: None,
        }];
        let recommended_clips = suggest_clips(&chapters, dur);

        return Ok(ProjectImport {
            id: Uuid::new_v4().to_string(),
            name,
            root_dir,
            master_video_path: Some(path.to_string_lossy().into_owned()),
            share_video_path: None,
            narration_text: String::new(),
            chapters,
            recommended_clips,
            probe,
            created_at: Utc::now(),
        });
    }

    // Directory mode: inspect for structured manifest, narration files, and rendered MP4s.
    let canon_root = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let manifest_path = find_first_existing_safe(
        &canon_root,
        &[
            path.join("raea_work").join("parts_manifest.json"),
            path.join("parts_manifest.json"),
        ],
    );

    let timeline_path = find_first_existing_safe(
        &canon_root,
        &[
            path.join("raea_work").join("final_timeline.py"),
            path.join("final_timeline.py"),
        ],
    );

    let master_video = find_video_by_hint(
        &canon_root,
        &[
            path.join("raea_work").join("out_final"),
            path.join("out_final"),
            path.to_path_buf(),
        ],
        "MASTER",
    );
    let share_video = find_video_by_hint(
        &canon_root,
        &[
            path.join("raea_work").join("out_final"),
            path.join("out_final"),
            path.to_path_buf(),
        ],
        "SHARE",
    );

    let (narration_text, detected_episode_name) = find_narration_text(path, &canon_root);
    let mut chapters = if let Some(ref mp) = manifest_path {
        parse_manifest_chapters(&canon_root, mp, timeline_path.as_deref())?
    } else {
        Vec::new()
    };

    // Attach narration paragraph excerpts to chapters when available.
    if !narration_text.is_empty() && !chapters.is_empty() {
        let blocks = split_narration_blocks(&narration_text, chapters.len());
        for (chap, excerpt) in chapters.iter_mut().zip(blocks) {
            chap.narration_excerpt = Some(excerpt);
        }
    }

    let primary_video = master_video.as_ref().or(share_video.as_ref());
    let probe = primary_video.and_then(|p| media.probe(p).ok());
    let total_dur = probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0);

    if chapters.is_empty() {
        chapters.push(ChapterMarker {
            index: 1,
            start_sec: 0.0,
            end_sec: total_dur,
            title: "Pembukaan".into(),
            narration_excerpt: if narration_text.is_empty() {
                None
            } else {
                Some(narration_text.chars().take(240).collect())
            },
        });
    }

    let name = detected_episode_name.unwrap_or_else(|| {
        master_video
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(|s| s.replace("_MASTER", "").replace('_', " "))
            .unwrap_or_else(|| {
                path.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Episode")
                    .replace('_', " ")
            })
    });

    let recommended_clips = suggest_clips(&chapters, total_dur);

    Ok(ProjectImport {
        id: Uuid::new_v4().to_string(),
        name,
        root_dir: path.to_string_lossy().into_owned(),
        master_video_path: master_video.map(|p| p.to_string_lossy().into_owned()),
        share_video_path: share_video.map(|p| p.to_string_lossy().into_owned()),
        narration_text,
        chapters,
        recommended_clips,
        probe,
        created_at: Utc::now(),
    })
}

const MAX_PROJECT_TEXT_BYTES: u64 = 2 * 1024 * 1024;

fn is_safe_project_file(canon_root: &Path, candidate: &Path) -> bool {
    let Ok(sym) = std::fs::symlink_metadata(candidate) else {
        return false;
    };
    if sym.file_type().is_symlink() || !sym.file_type().is_file() {
        return false;
    }
    let Ok(canon_file) = std::fs::canonicalize(candidate) else {
        return false;
    };
    canon_file.starts_with(canon_root)
}

fn read_bounded_project_text(canon_root: &Path, candidate: &Path) -> Option<String> {
    if !is_safe_project_file(canon_root, candidate) {
        return None;
    }
    let meta = std::fs::metadata(candidate).ok()?;
    if meta.len() > MAX_PROJECT_TEXT_BYTES {
        return None;
    }
    std::fs::read_to_string(candidate).ok()
}

fn find_first_existing_safe(canon_root: &Path, paths: &[PathBuf]) -> Option<PathBuf> {
    paths
        .iter()
        .find(|p| is_safe_project_file(canon_root, p))
        .cloned()
}

fn find_video_by_hint(canon_root: &Path, dirs: &[PathBuf], hint: &str) -> Option<PathBuf> {
    let hint_upper = hint.to_ascii_uppercase();
    let mut fallback: Option<PathBuf> = None;
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !is_safe_project_file(canon_root, &p) {
                    continue;
                }
                if p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("mp4"))
                    .unwrap_or(false)
                {
                    let fname = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_ascii_uppercase();
                    if fname.contains(&hint_upper) {
                        return Some(p);
                    }
                    if fallback.is_none() && hint_upper == "MASTER" {
                        fallback = Some(p);
                    }
                }
            }
        }
    }
    fallback
}

fn find_narration_text(root: &Path, canon_root: &Path) -> (String, Option<String>) {
    let content_dir = root.join("content");
    let content_is_real_dir = std::fs::symlink_metadata(&content_dir)
        .map(|m| m.file_type().is_dir() && !m.file_type().is_symlink())
        .unwrap_or(false);
    let search_dirs: Vec<PathBuf> = if content_is_real_dir {
        let mut dirs = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&content_dir) {
            for e in entries.flatten() {
                let ep = e.path();
                let is_real_dir = std::fs::symlink_metadata(&ep)
                    .map(|m| m.file_type().is_dir() && !m.file_type().is_symlink())
                    .unwrap_or(false);
                if is_real_dir {
                    dirs.push(ep);
                }
            }
        }
        dirs.push(content_dir);
        dirs
    } else {
        vec![root.to_path_buf()]
    };

    for dir in search_dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("txt"))
                    .unwrap_or(false)
                {
                    if let Some(text) = read_bounded_project_text(canon_root, &p) {
                        let ep_name = dir
                            .file_name()
                            .and_then(|s| s.to_str())
                            .filter(|s| *s != "content")
                            .map(|s| s.replace('_', " "));
                        return (text, ep_name);
                    }
                }
            }
        }
    }
    (String::new(), None)
}

fn parse_manifest_chapters(
    canon_root: &Path,
    manifest_path: &Path,
    timeline_py: Option<&Path>,
) -> Result<Vec<ChapterMarker>> {
    let raw = read_bounded_project_text(canon_root, manifest_path).ok_or_else(|| {
        KanalCastError::Validation("Manifest file is unreadable, too large (>2 MB), or outside project root.".into())
    })?;
    let json: serde_json::Value = serde_json::from_str(&raw)?;
    let fps = json["fps"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(30.0);

    let parts_obj = match json["parts"].as_object() {
        Some(obj) => obj,
        None => return Ok(Vec::new()),
    };

    // Parse optional transition padding frames from final_timeline.py so timestamps stay frame-exact.
    let (intro_pad, transitions) = timeline_py
        .and_then(|p| read_bounded_project_text(canon_root, p))
        .map(|src| parse_timeline_gaps(&src))
        .unwrap_or((0, std::collections::HashMap::new()));

    let mut part_ids: Vec<usize> = parts_obj
        .keys()
        .filter_map(|k| k.parse::<usize>().ok())
        .collect();
    part_ids.sort();

    let mut cursor_f: u64 = 0;
    let mut chapters = Vec::new();

    for (idx, pid) in part_ids.iter().enumerate() {
        let pid_str = pid.to_string();
        let part = &parts_obj[&pid_str];
        let live_frames: u64 = part["shots"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|s| s["frames"].as_u64().unwrap_or(0))
                    .sum()
            })
            .unwrap_or(0);

        let head_pad = if idx == 0 {
            intro_pad
        } else {
            let prev_key = format!("{}_{}", part_ids[idx - 1], pid);
            transitions.get(&prev_key).map(|t| t.2).unwrap_or(0)
        };
        let (tail_pad, hold_dark) = if idx + 1 < part_ids.len() {
            let next_key = format!("{}_{}", pid, part_ids[idx + 1]);
            transitions
                .get(&next_key)
                .map(|t| (t.0, t.1))
                .unwrap_or((0, 0))
        } else {
            (0, 0)
        };

        let start_sec = if idx == 0 {
            0.0
        } else {
            (cursor_f + head_pad) as f64 / fps
        };
        let end_f = cursor_f + head_pad + live_frames + tail_pad;
        let end_sec = end_f as f64 / fps;

        let raw_title = part["title"]
            .as_str()
            .unwrap_or("Bagian")
            .to_string();
        let clean_title = clean_chapter_title(&raw_title);

        chapters.push(ChapterMarker {
            index: idx + 1,
            start_sec,
            end_sec,
            title: clean_title,
            narration_excerpt: None,
        });

        cursor_f = end_f + hold_dark;
    }

    Ok(chapters)
}

/// Parses `(tail_pad_f, hold_dark_f, head_pad_f)` from `final_timeline.py`.
fn parse_timeline_gaps(src: &str) -> (u64, std::collections::HashMap<String, (u64, u64, u64)>) {
    let intro = intro_pad_re()
        .captures(src)
        .and_then(|c| c[1].parse::<u64>().ok())
        .unwrap_or(0);

    let mut map = std::collections::HashMap::new();
    for cap in transition_re().captures_iter(src) {
        let key = cap[1].to_string();
        let tail = cap[2].parse::<u64>().unwrap_or(0);
        let hold = cap[3].parse::<u64>().unwrap_or(0);
        let head = cap[4].parse::<u64>().unwrap_or(0);
        map.insert(key, (tail, hold, head));
    }
    (intro, map)
}

fn clean_chapter_title(raw: &str) -> String {
    let stripped = part_prefix_re().replace(raw.trim(), "").to_string();
    explainer_parens_re()
        .replace_all(&stripped, "")
        .trim()
        .to_string()
}

fn split_narration_blocks(text: &str, count: usize) -> Vec<String> {
    let paragraphs: Vec<String> = text
        .split("\n\n")
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .collect();
    if paragraphs.len() >= count {
        return paragraphs.into_iter().take(count).collect();
    }
    if paragraphs.is_empty() || count == 0 {
        return Vec::new();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let chunk = (words.len() / count).max(1);
    (0..count)
        .map(|i| {
            let start = i * chunk;
            let end = if i + 1 == count {
                words.len()
            } else {
                ((i + 1) * chunk).min(words.len())
            };
            if start < words.len() {
                words[start..end].join(" ")
            } else {
                String::new()
            }
        })
        .collect()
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

fn format_srt_time(sec: f64) -> String {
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

fn truncate_on_word_boundary(text: &str, max_chars: usize) -> String {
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

pub fn is_localhost_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    crate::http::is_localhost_url(raw)
}

fn sanitized_endpoint_label(endpoint: &str) -> String {
    url::Url::parse(endpoint)
        .ok()
        .map(|u| format!("{}{}", u.host_str().unwrap_or("unknown"), u.path()))
        .unwrap_or_else(|| "endpoint".to_string())
}

fn validate_safe_gemini_model_id(model: &str) -> Result<&str> {
    let clean = model.trim();
    if clean.is_empty()
        || clean.len() > 128
        || clean.contains("..")
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(KanalCastError::Config(
            "Invalid Gemini model ID. Use only alphanumeric characters and - _ . (no path traversal).".into(),
        ));
    }
    Ok(clean)
}

/// Resolves an OpenAI or OpenAI-compatible chat completions endpoint from a base URL.
pub fn resolve_openai_chat_url(base_url: &str) -> Result<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok("https://api.openai.com/v1/chat/completions".to_string());
    }
    let _validated = validate_outbound_api_base_url(trimmed, "LLM Base URL")?;
    if trimmed.ends_with("/chat/completions") {
        Ok(trimmed.to_string())
    } else {
        Ok(format!("{trimmed}/chat/completions"))
    }
}

/// Resolves an OpenAI or OpenAI-compatible `/models` endpoint from a base URL.
pub fn resolve_openai_models_url(base_url: &str) -> Result<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok("https://api.openai.com/v1/models".to_string());
    }
    let _validated = validate_outbound_api_base_url(trimmed, "Base URL")?;
    if trimmed.ends_with("/models") {
        Ok(trimmed.to_string())
    } else {
        let root = trimmed
            .strip_suffix("/chat/completions")
            .or_else(|| trimmed.strip_suffix("/audio/transcriptions"))
            .unwrap_or(trimmed)
            .trim_end_matches('/');
        Ok(format!("{root}/models"))
    }
}

/// Fetches available model IDs directly from Gemini, Anthropic, OpenAI, or any OpenAI-compatible `/models` API.
pub async fn fetch_available_models(
    provider: &str,
    base_url: Option<&str>,
    api_key: Option<&str>,
) -> Result<Vec<String>> {
    let prov = provider.trim().to_ascii_lowercase();
    let client = api_client();
    let key = api_key
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(ref k) = key {
        let lower = k.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Err(KanalCastError::Config(
                "Stored API key looks like a URL (http:// or https://) instead of an API key. Paste your real API key in Settings -> AI & Whisper and click Save Configuration."
                    .into(),
            ));
        }
    }

    let mut models: Vec<String> = match prov.as_str() {
        "gemini" => {
            let k = key.ok_or_else(|| {
                KanalCastError::Config(
                    "LLM_API_KEY is required to list Google Gemini models.".into(),
                )
            })?;
            let resp = client
                .get("https://generativelanguage.googleapis.com/v1beta/models")
                .header("x-goog-api-key", &k)
                .send()
                .await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "gemini".into(),
                    message: format!("Gemini models returned {status}: {}", error_snippet(&text, 300)),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            val["models"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter(|m| {
                            m["supportedGenerationMethods"]
                                .as_array()
                                .map(|methods| {
                                    methods
                                        .iter()
                                        .any(|x| x.as_str() == Some("generateContent"))
                                })
                                .unwrap_or(true)
                        })
                        .filter_map(|m| m["name"].as_str())
                        .map(|n| n.strip_prefix("models/").unwrap_or(n).to_string())
                        .collect()
                })
                .unwrap_or_default()
        }
        "anthropic" => {
            let k = key.ok_or_else(|| {
                KanalCastError::Config(
                    "LLM_API_KEY is required to list Anthropic models.".into(),
                )
            })?;
            let resp = client
                .get("https://api.anthropic.com/v1/models")
                .header("x-api-key", &k)
                .header("anthropic-version", "2023-06-01")
                .send()
                .await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "anthropic".into(),
                    message: format!("Anthropic models returned {status}: {}", error_snippet(&text, 300)),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            val["data"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| m["id"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        }
        "openai" | "openai_compatible" => {
            let base = if prov == "openai" {
                ""
            } else {
                base_url.unwrap_or("")
            };
            if prov == "openai_compatible" && base.trim().is_empty() {
                return Err(KanalCastError::Config(
                    "Enter an AI Base URL first (e.g., https://openrouter.ai/api/v1 or http://127.0.0.1:11434/v1).".into(),
                ));
            }
            let endpoint = resolve_openai_models_url(base)?;
            if key.is_none() && !is_localhost_url(&endpoint) {
                return Err(KanalCastError::Config(
                    "API key is required to list models for non-local endpoints.".into(),
                ));
            }
            let mut req = client.get(&endpoint);
            // Never transmit cloud API keys over plaintext localhost HTTP endpoints.
            if !is_localhost_url(&endpoint) {
                if let Some(k) = key.as_deref() {
                    req = req.bearer_auth(k);
                }
            }
            let resp = req.send().await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "llm".into(),
                    message: format!(
                        "Models endpoint ({}) returned {status}: {}",
                        sanitized_endpoint_label(&endpoint),
                        error_snippet(&text, 300)
                    ),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            if let Some(arr) = val["data"].as_array() {
                arr.iter()
                    .filter_map(|m| m["id"].as_str().map(String::from))
                    .collect()
            } else if let Some(arr) = val["models"].as_array() {
                arr.iter()
                    .filter_map(|m| m["name"].as_str().or_else(|| m["id"].as_str()).map(String::from))
                    .collect()
            } else {
                Vec::new()
            }
        }
        other => {
            return Err(KanalCastError::Config(format!(
                "Unsupported AI provider '{other}'. Expected gemini, openai, openai_compatible, or anthropic."
            )));
        }
    };

    models.sort();
    models.dedup();
    Ok(models)
}

/// Extracts the outermost JSON object from LLM text that may include markdown fences or wrapper prose.
pub fn extract_json_object(raw: &str) -> &str {
    let cleaned = raw
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}')) {
        if start < end {
            return &cleaned[start..=end];
        }
    }
    cleaned
}

async fn call_openai_compatible(
    client: &reqwest::Client,
    endpoint: &str,
    api_key: Option<&str>,
    model: &str,
    prompt: &str,
    expect_json: bool,
) -> Result<String> {
    let build_req = |with_json_fmt: bool| {
        let mut body = serde_json::json!({
            "model": model,
            "messages": [{ "role": "user", "content": prompt }]
        });
        if with_json_fmt {
            body["response_format"] = serde_json::json!({ "type": "json_object" });
        }
        let mut req = client.post(endpoint).json(&body);
        if !is_localhost_url(endpoint) {
            if let Some(key) = api_key.filter(|k| !k.is_empty()) {
                req = req.bearer_auth(key);
            }
        }
        req
    };

    let resp = build_req(expect_json).send().await?;
    let resp = if expect_json && (resp.status().as_u16() == 400 || resp.status().as_u16() == 422) {
        // Some OpenAI-compatible proxies and local models reject `response_format: json_object`.
        build_req(false).send().await?
    } else {
        resp
    };

    let status = resp.status();
    let body_text = resp.text().await?;
    if !status.is_success() {
        let hint = if status.as_u16() == 404 {
            format!(
                " (Model '{model}' may not exist on this endpoint; click 'Load Models' in Settings -> AI & Whisper to pick an available model ID.)"
            )
        } else {
            String::new()
        };
        return Err(KanalCastError::PlatformApi {
            platform: "llm".into(),
            message: format!(
                "AI endpoint ({}) returned {status}: {}{hint}",
                sanitized_endpoint_label(endpoint),
                error_snippet(&body_text, 400)
            ),
        });
    }
    let val: serde_json::Value = serde_json::from_str(&body_text)?;
    Ok(val["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("{}")
        .to_string())
}

async fn call_configured_llm(cfg: &AppConfig, prompt: &str, expect_json: bool) -> Result<String> {
    let provider = cfg.llm_provider.trim().to_ascii_lowercase();
    let api_key = SecretStore::llm_api_key_for_provider(cfg, &provider);
    if let Some(ref k) = api_key {
        let lower = k.trim().to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Err(KanalCastError::Config(
                "Stored API key looks like a URL (http:// or https://) instead of an API key. Paste your real API key in Settings -> AI & Whisper and click Save Configuration."
                    .into(),
            ));
        }
    }
    let client = api_client();

    match provider.as_str() {
        "openai" | "openai_compatible" => {
            let endpoint = if provider == "openai_compatible" {
                if cfg.llm_base_url.trim().is_empty() {
                    return Err(KanalCastError::Config(
                        "LLM_BASE_URL is required when Provider AI is set to OpenAI-Compatible.".into(),
                    ));
                }
                resolve_openai_chat_url(&cfg.llm_base_url)?
            } else {
                resolve_openai_chat_url("")?
            };
            if api_key.is_none() && !is_localhost_url(&endpoint) {
                return Err(KanalCastError::Config(
                    "LLM_API_KEY is not configured. Save your API key in Settings first.".into(),
                ));
            }
            call_openai_compatible(
                &client,
                &endpoint,
                api_key.as_deref(),
                &cfg.llm_model,
                prompt,
                expect_json,
            )
            .await
        }
        "anthropic" => {
            let key = api_key.ok_or_else(|| {
                KanalCastError::Config(
                    "LLM_API_KEY is not configured. Save your Anthropic API key in Settings first.".into(),
                )
            })?;
            let resp = client
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", &key)
                .header("anthropic-version", "2023-06-01")
                .json(&serde_json::json!({
                    "model": cfg.llm_model,
                    "max_tokens": if expect_json { 1800 } else { 1024 },
                    "messages": [{ "role": "user", "content": prompt }]
                }))
                .send()
                .await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "anthropic".into(),
                    message: format!("Anthropic returned {status}: {}", error_snippet(&text, 400)),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            Ok(val["content"][0]["text"]
                .as_str()
                .unwrap_or("{}")
                .to_string())
        }
        "gemini" => {
            let key = api_key.ok_or_else(|| {
                KanalCastError::Config(
                    "LLM_API_KEY is not configured. Save your Gemini API key in Settings first.".into(),
                )
            })?;
            let model = validate_safe_gemini_model_id(&cfg.llm_model)?;
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
            );
            let mut body = serde_json::json!({
                "contents": [{ "parts": [{ "text": prompt }] }]
            });
            if expect_json {
                body["generationConfig"] = serde_json::json!({ "responseMimeType": "application/json" });
            }
            let resp = client
                .post(&url)
                .header("x-goog-api-key", &key)
                .json(&body)
                .send()
                .await?;
            let status = resp.status();
            let text = resp.text().await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "gemini".into(),
                    message: format!("Gemini returned {status}: {}", error_snippet(&text, 400)),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            Ok(val["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .unwrap_or("{}")
                .to_string())
        }
        other => Err(KanalCastError::Config(format!(
            "Unsupported AI provider '{other}'. Expected gemini, openai, openai_compatible, or anthropic."
        ))),
    }
}

/// Sends a general-purpose text prompt to the user's configured LLM provider.
pub async fn call_llm_text(cfg: &AppConfig, system: &str, prompt: &str) -> Result<String> {
    let combined = format!("{system}\n\n{prompt}");
    let reply = call_configured_llm(cfg, &combined, false).await?;
    Ok(reply.trim().to_string())
}

/// AI Viral Auto-Clipper: inspects timestamped `.SRT` transcript cues (or chapter excerpts)
/// across the ENTIRE video using multi-chunk scanning (covering 60+ minute videos/podcasts)
/// plus optional audio vocal-energy peaks, selecting 3-6 standalone high-retention moments (18s-65s).
/// Falls back to a transcript hook-density + audio-energy heuristic when no LLM API key is configured.
pub async fn detect_ai_viral_clips(
    project: &ProjectImport,
    srt_content: &str,
    cfg: &AppConfig,
) -> Result<Vec<ClipPreset>> {
    detect_ai_viral_clips_with_peaks(project, srt_content, &[], cfg).await
}

fn split_transcript_chunks(lines: &[String], max_chars: usize, max_chunks: usize) -> Vec<String> {
    if lines.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut cur = String::new();
    for line in lines {
        if !cur.is_empty() && cur.len() + line.len() + 1 > max_chars {
            chunks.push(std::mem::take(&mut cur));
            if chunks.len() >= max_chunks {
                break;
            }
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(line);
    }
    if !cur.is_empty() && chunks.len() < max_chunks {
        chunks.push(cur);
    }
    chunks
}

fn clips_overlap_heavily(a: &ClipPreset, b: &ClipPreset) -> bool {
    let overlap_s = a.start_sec.max(b.start_sec);
    let overlap_e = a.end_sec.min(b.end_sec);
    if overlap_e <= overlap_s {
        return false;
    }
    let overlap = overlap_e - overlap_s;
    let min_len = (a.end_sec - a.start_sec).min(b.end_sec - b.start_sec).max(1.0);
    overlap / min_len >= 0.35 || (a.start_sec - b.start_sec).abs() < 15.0
}

pub async fn detect_ai_viral_clips_with_peaks(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
    cfg: &AppConfig,
) -> Result<Vec<ClipPreset>> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(5.0);

    let cues = crate::captions::parse_srt(srt_content);

    let mut transcript_lines = Vec::new();
    if !cues.is_empty() {
        for cue in &cues {
            transcript_lines.push(format!(
                "[{:.1}s-{:.1}s] {}",
                cue.start_sec, cue.end_sec, cue.text
            ));
        }
    } else {
        for ch in &project.chapters {
            let excerpt = ch.narration_excerpt.as_deref().unwrap_or("");
            if !excerpt.trim().is_empty() || project.chapters.len() > 1 {
                transcript_lines.push(format!(
                    "[{:.1}s-{:.1}s] {}: {}",
                    ch.start_sec, ch.end_sec, ch.title, excerpt
                ));
            }
        }
    }

    if transcript_lines.is_empty() && audio_peaks.is_empty() {
        return Ok(suggest_clips(&project.chapters, total_dur));
    }

    // Cover up to 6 chunks (~57,000 chars -> 60+ minutes of dialogue) instead of stopping at 11k.
    let chunks = split_transcript_chunks(&transcript_lines, 9_500, 6);
    let lang_hint = if cfg.ui_language.eq_ignore_ascii_case("en") {
        "Write clip labels and reasons in concise English."
    } else {
        "Tulis label klip dan alasan dalam Bahasa Indonesia singkat tanpa em dash."
    };

    let peaks_hint = if audio_peaks.is_empty() {
        String::new()
    } else {
        let stamps: Vec<String> = audio_peaks
            .iter()
            .take(12)
            .map(|p| format!("{:.1}s ({:.1} dB)", p.time_sec, p.rms_db))
            .collect();
        format!(
            "\nHigh-energy audio moments (laughter, vocal emphasis, climax peaks): {}\n",
            stamps.join(", ")
        )
    };

    let per_chunk_target = if chunks.len() > 1 { "2 to 3" } else { "3 to 5" };
    let mut llm_candidates: Vec<ClipPreset> = Vec::new();

    for (chunk_idx, chunk_text) in chunks.iter().enumerate() {
        let prompt = format!(
            "You are an expert short-form viral video editor (YouTube Shorts, TikTok, Instagram Reels).\n\
             Video title: {}\n\
             Total video duration: {:.1} seconds. (Transcript segment {}/{})\n\
             {lang_hint}{peaks_hint}\n\
             Timestamped transcript:\n{chunk_text}\n\n\
             Select {per_chunk_target} standalone high-retention moments (each 18 to 65 seconds long, never exceeding {:.1}s) \
             that open with a strong curiosity hook or dramatic claim and end on a complete thought.\n\
             Return STRICT JSON ONLY with this exact schema:\n\
             {{\"clips\": [{{\"label\": \"Short hook title\", \"start_sec\": 12.5, \"end_sec\": 48.0, \"score\": 91, \"reason\": \"Why viewers stay until the end\"}}]}}",
            project.name,
            total_dur,
            chunk_idx + 1,
            chunks.len(),
            total_dur
        );

        let Ok(raw) = call_configured_llm(cfg, &prompt, true).await else {
            // If LLM is unconfigured or fails on the first chunk, break straight to offline heuristic.
            if chunk_idx == 0 {
                break;
            }
            continue;
        };

        let json_str = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
            if let Some(arr) = val["clips"].as_array() {
                for (idx, item) in arr.iter().enumerate().take(6) {
                    let s = item["start_sec"].as_f64().unwrap_or(-1.0);
                    let e = item["end_sec"].as_f64().unwrap_or(-1.0);
                    if !s.is_finite() || !e.is_finite() || s < 0.0 || e <= s + 5.0 {
                        continue;
                    }
                    let start_clamped = s.clamp(0.0, (total_dur - 5.0).max(0.0));
                    let end_clamped = e.clamp(start_clamped + 5.0, total_dur);
                    let label = item["label"]
                        .as_str()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(String::from)
                        .unwrap_or_else(|| format!("AI Highlight {}", idx + 1));
                    let reason = item["reason"]
                        .as_str()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(String::from)
                        .unwrap_or_else(|| "High-retention standalone moment.".into());
                    let has_peak = audio_peaks
                        .iter()
                        .any(|p| p.time_sec >= start_clamped && p.time_sec <= end_clamped);
                    let base_score = item["score"].as_u64().map(|v| v.clamp(50, 99) as u8).unwrap_or(85);
                    let boosted_score = if has_peak {
                        base_score.saturating_add(3).min(99)
                    } else {
                        base_score
                    };
                    llm_candidates.push(ClipPreset {
                        id: format!("ai-clip-{}-{}", chunk_idx + 1, idx + 1),
                        label: label.clone(),
                        start_sec: (start_clamped * 10.0).round() / 10.0,
                        end_sec: (end_clamped * 10.0).round() / 10.0,
                        reason,
                        score: Some(boosted_score),
                        hook_banner_text: Some(label),
                        ..ClipPreset::default()
                    });
                }
            }
        }
    }

    if !llm_candidates.is_empty() {
        llm_candidates.sort_by_key(|a| std::cmp::Reverse(a.score));
        let mut deduped: Vec<ClipPreset> = Vec::new();
        for mut clip in llm_candidates {
            if deduped.iter().any(|existing| clips_overlap_heavily(existing, &clip)) {
                continue;
            }
            clip.id = format!("ai-clip-{}", deduped.len() + 1);
            deduped.push(clip);
            if deduped.len() >= 6 {
                break;
            }
        }
        if !deduped.is_empty() {
            return Ok(deduped);
        }
    }

    // Smart offline fallback when no LLM API key is configured: score 25-45s cue windows by
    // hook density + speech cadence + vocal energy peaks across the full video.
    if !cues.is_empty() {
        let mut windows: Vec<(f64, f64, u8, String, bool)> = Vec::new();
        let hook_terms = [
            "?", "ternyata", "rahasia", "kenapa", "mengapa", "bahaya", "fakta", "jangan",
            "kesalahan", "caranya", "tips", "penting", "why", "secret", "mistake", "never",
            "actually", "truth", "how to",
        ];
        for i in 0..cues.len() {
            let start = cues[i].start_sec;
            let mut end = cues[i].end_sec;
            let mut combined = cues[i].text.clone();
            let mut j = i + 1;
            while j < cues.len() && (cues[j].end_sec - start) <= 44.0 {
                end = cues[j].end_sec;
                combined.push(' ');
                combined.push_str(&cues[j].text);
                j += 1;
            }
            let span = end - start;
            if span < 15.0 {
                continue;
            }
            let lower = combined.to_ascii_lowercase();
            let hits = hook_terms.iter().filter(|t| lower.contains(**t)).count();
            let word_rate = combined.split_whitespace().count() as f64 / span.max(1.0);
            let peak_hit = audio_peaks
                .iter()
                .any(|p| p.time_sec >= start && p.time_sec <= end);
            let peak_bonus = if peak_hit { 9.0 } else { 0.0 };
            let score = (66.0 + (hits as f64 * 6.0) + (word_rate * 4.0).min(12.0) + peak_bonus)
                .round()
                .clamp(65.0, 96.0) as u8;
            let preview: String = cues[i].text.chars().take(46).collect();
            windows.push((start, end.min(total_dur), score, preview, peak_hit));
        }
        windows.sort_by_key(|a| std::cmp::Reverse(a.2));
        let mut picked: Vec<ClipPreset> = Vec::new();
        for (start, end, score, preview, peak_hit) in windows {
            let cand = ClipPreset {
                id: format!("transcript-clip-{}", picked.len() + 1),
                label: format!("Clip {}: {preview}", picked.len() + 1),
                start_sec: (start * 10.0).round() / 10.0,
                end_sec: (end * 10.0).round() / 10.0,
                reason: if peak_hit {
                    "Selected from high-energy vocal peak + transcript hook density.".into()
                } else {
                    "Selected from transcript hook density & complete sentence boundaries.".into()
                },
                score: Some(score),
                ..ClipPreset::default()
            };
            if picked.iter().any(|p| clips_overlap_heavily(p, &cand)) {
                continue;
            }
            picked.push(cand);
            if picked.len() >= 5 {
                break;
            }
        }
        if !picked.is_empty() {
            return Ok(picked);
        }
    }

    // Pure audio-peak fallback when video has no transcript yet (e.g. gaming/reaction highlights).
    if !audio_peaks.is_empty() {
        let mut picked = Vec::new();
        for (idx, peak) in audio_peaks.iter().take(4).enumerate() {
            let s = (peak.time_sec - 8.0).max(0.0);
            let e = (s + 35.0).min(total_dur);
            if e - s < 8.0 {
                continue;
            }
            let cand = ClipPreset {
                id: format!("audio-peak-{}", idx + 1),
                label: format!("Audio Highlight #{} ({})", idx + 1, format_youtube_timestamp(peak.time_sec)),
                start_sec: (s * 10.0).round() / 10.0,
                end_sec: (e * 10.0).round() / 10.0,
                reason: format!("Strong audio energy peak ({:.1} dB) detected around {}.", peak.rms_db, format_youtube_timestamp(peak.time_sec)),
                score: Some(80),
                ..ClipPreset::default()
            };
            if picked.iter().any(|p| clips_overlap_heavily(p, &cand)) {
                continue;
            }
            picked.push(cand);
        }
        if !picked.is_empty() {
            return Ok(picked);
        }
    }

    Ok(suggest_clips(&project.chapters, total_dur))
}

/// Sanitizes Highlight Montage segments cleanly within `[0..total_dur]` enforcing sane durations.
pub fn sanitize_montage_segments(
    raw: &[MontageSegment],
    total_dur: f64,
) -> Vec<MontageSegment> {
    let max_d = total_dur.max(5.0);
    let mut out = Vec::new();
    let mut cum_dur = 0.0_f64;
    for seg in raw {
        if !seg.start_sec.is_finite() || !seg.end_sec.is_finite() {
            continue;
        }
        let s = (seg.start_sec.clamp(0.0, (max_d - 2.5).max(0.0)) * 10.0).round() / 10.0;
        let e = (seg.end_sec.clamp(s + 2.5, max_d) * 10.0).round() / 10.0;
        let dur = e - s;
        if dur < 2.4 {
            continue;
        }
        if cum_dur + dur > 88.0 && out.len() >= 2 {
            break;
        }
        out.push(MontageSegment {
            start_sec: s,
            end_sec: e,
            role: if seg.role.trim().is_empty() {
                format!("Scene {}", out.len() + 1)
            } else {
                seg.role.trim().to_string()
            },
            note: seg.note.trim().to_string(),
        });
        cum_dur += dur;
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// Deterministic offline Highlight Montage builder selecting 3-5 varied moments (Hook -> Core -> Climax).
pub fn suggest_montages_offline(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
) -> Vec<MontagePlan> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(12.0);
    let cues = crate::captions::parse_srt(srt_content);
    let mut plans = Vec::new();

    // Plan 1: Hook -> Core -> Climax across audio peaks or chapters/cues
    let mut story_segs: Vec<MontageSegment> = Vec::new();
    let anchor_points: Vec<(f64, String, String)> = if !cues.is_empty() {
        let mut pts = Vec::new();
        let n = cues.len();
        let picks = [0, n / 3, (n * 2) / 3, n.saturating_sub(2)];
        let roles = ["Hook", "Poin Inti", "Fakta Kunci", "Klimaks"];
        for (k, &idx) in picks.iter().enumerate() {
            if let Some(c) = cues.get(idx) {
                let s = c.start_sec.max(0.0);
                let e = (s + 9.5).min(total_dur);
                if e - s >= 3.0 {
                    pts.push((s, roles[k].to_string(), c.text.chars().take(55).collect()));
                }
            }
        }
        pts
    } else if project.chapters.len() >= 2 {
        project
            .chapters
            .iter()
            .take(4)
            .enumerate()
            .map(|(k, ch)| {
                let role = if k == 0 {
                    "Hook".to_string()
                } else {
                    format!("Bab {}", k + 1)
                };
                (ch.start_sec, role, ch.title.clone())
            })
            .collect()
    } else {
        vec![
            (0.0, "Hook".into(), "Pembuka cepat".into()),
            ((total_dur * 0.35).min(total_dur - 4.0), "Inti".into(), "Bagian tengah".into()),
            ((total_dur * 0.72).min(total_dur - 4.0), "Klimaks".into(), "Poin utama".into()),
        ]
    };

    for (s, role, note) in anchor_points {
        let s_clamped = s.clamp(0.0, (total_dur - 3.5).max(0.0));
        let e_clamped = (s_clamped + 10.0).min(total_dur);
        if story_segs
            .iter()
            .any(|ex| (ex.start_sec - s_clamped).abs() < 4.0)
        {
            continue;
        }
        story_segs.push(MontageSegment {
            start_sec: (s_clamped * 10.0).round() / 10.0,
            end_sec: (e_clamped * 10.0).round() / 10.0,
            role,
            note,
        });
    }
    let clean_story = sanitize_montage_segments(&story_segs, total_dur);
    if clean_story.len() >= 2 {
        plans.push(MontagePlan {
            id: "montage-story".into(),
            label: "Montage 1: Hook, Inti & Klimaks".into(),
            reason: "Menggabungkan pembuka menarik, poin tengah, dan klimaks akhir ke 1 video pendek.".into(),
            score: Some(89),
            transition: "cut".into(),
            segments: clean_story,
        });
    }

    // Plan 2: Peak-first fast montage (if >= 2 spaced audio peaks exist)
    if audio_peaks.len() >= 2 {
        let mut peak_segs = Vec::new();
        for (i, pk) in audio_peaks.iter().take(4).enumerate() {
            let s = (pk.time_sec - 3.5).max(0.0);
            let e = (s + 9.0).min(total_dur);
            if e - s < 3.0
                || peak_segs
                    .iter()
                    .any(|ex: &MontageSegment| (ex.start_sec - s).abs() < 4.0)
            {
                continue;
            }
            peak_segs.push(MontageSegment {
                start_sec: (s * 10.0).round() / 10.0,
                end_sec: (e * 10.0).round() / 10.0,
                role: if i == 0 {
                    "Hook Energi".into()
                } else {
                    format!("Puncak #{}", i + 1)
                },
                note: format!("Energi vokal {:.1} dB ({})", pk.rms_db, format_youtube_timestamp(pk.time_sec)),
            });
        }
        let clean_peaks = sanitize_montage_segments(&peak_segs, total_dur);
        if clean_peaks.len() >= 2 {
            plans.push(MontagePlan {
                id: "montage-peaks".into(),
                label: "Montage 2: Kompilasi Puncak Audio".into(),
                reason: "Menjahit momen intonasi tertinggi secara berurutan dengan transisi cepat.".into(),
                score: Some(86),
                transition: "crossfade".into(),
                segments: clean_peaks,
            });
        }
    }

    plans
}

/// Uses AI (+ full-timeline `.SRT` & audio peaks) to propose 2-3 cohesive multi-scene Highlight
/// Montages (`Hook -> Inti -> Klimaks -> Penutup`), falling back cleanly offline if unconfigured.
pub async fn detect_ai_highlight_montages(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
    cfg: &AppConfig,
) -> Result<Vec<MontagePlan>> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(12.0);
    let sampled_srt = build_sampled_srt_for_llm(srt_content, 13_000);
    if sampled_srt.trim().is_empty() && project.chapters.len() < 2 {
        return Ok(suggest_montages_offline(project, srt_content, audio_peaks));
    }

    let lang_hint = if cfg.ui_language.eq_ignore_ascii_case("en") {
        "Write montage labels, reasons, roles, and notes in crisp English."
    } else {
        "Tulis label, alasan, peran scene, dan catatan dalam Bahasa Indonesia singkat tanpa em dash."
    };
    let peaks_hint = if audio_peaks.is_empty() {
        String::new()
    } else {
        let stamps: Vec<String> = audio_peaks
            .iter()
            .take(10)
            .map(|p| format!("{:.1}s ({:.1} dB)", p.time_sec, p.rms_db))
            .collect();
        format!("\nAudio energy peaks: {}\n", stamps.join(", "))
    };
    let source_text = if !sampled_srt.trim().is_empty() {
        sampled_srt
    } else {
        project
            .chapters
            .iter()
            .map(|c| format!("[{:.1}s-{:.1}s] {}", c.start_sec, c.end_sec, c.title))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let prompt = format!(
        "You are an expert short-form Highlight Montage editor (YouTube Shorts, TikTok, Reels).\n\
         Video title: {}\nTotal duration: {:.1}s.\n{lang_hint}{peaks_hint}\n\
         Timeline context:\n{source_text}\n\n\
         Design 2 or 3 distinct Highlight Montage compilations.\n\
         Each montage MUST stitch 3 to 5 non-contiguous scenes (each scene 4 to 16 seconds long, total 25 to 58 seconds, within 0..{:.1}s) \
         that flow together as a cohesive story (Hook -> Core Point -> Climax -> Closing).\n\
         Return STRICT JSON ONLY:\n\
         {{\"montages\": [{{\"label\": \"Short montage title\", \"reason\": \"Why this arc retains viewers\", \"score\": 94, \"transition\": \"cut\", \"segments\": [{{\"start_sec\": 42.0, \"end_sec\": 51.0, \"role\": \"Hook\", \"note\": \"Strong opening question\"}}]}}]}}",
        project.name, total_dur, total_dur
    );

    if let Ok(raw) = call_configured_llm(cfg, &prompt, true).await {
        let json_str = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
            if let Some(arr) = val["montages"].as_array() {
                let mut out = Vec::new();
                for (m_idx, item) in arr.iter().enumerate().take(4) {
                    let Some(segs_arr) = item["segments"].as_array() else {
                        continue;
                    };
                    let mut raw_segs = Vec::new();
                    for seg in segs_arr {
                        let s = seg["start_sec"].as_f64().unwrap_or(-1.0);
                        let e = seg["end_sec"].as_f64().unwrap_or(-1.0);
                        if s >= 0.0 && e > s + 2.0 {
                            raw_segs.push(MontageSegment {
                                start_sec: s,
                                end_sec: e,
                                role: seg["role"].as_str().unwrap_or("").to_string(),
                                note: seg["note"].as_str().unwrap_or("").to_string(),
                            });
                        }
                    }
                    let clean_segs = sanitize_montage_segments(&raw_segs, total_dur);
                    if clean_segs.len() < 2 {
                        continue;
                    }
                    let trans = match item["transition"].as_str().unwrap_or("cut").trim() {
                        "crossfade" => "crossfade".to_string(),
                        _ => "cut".to_string(),
                    };
                    out.push(MontagePlan {
                        id: format!("ai-montage-{}", out.len() + 1),
                        label: item["label"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .unwrap_or_else(|| format!("AI Highlight Montage #{}", m_idx + 1)),
                        reason: item["reason"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .unwrap_or_else(|| "Kompilasi adegan terbaik otomatis dari AI.".into()),
                        score: item["score"].as_u64().map(|v| v.clamp(60, 99) as u8),
                        transition: trans,
                        segments: clean_segs,
                    });
                }
                if !out.is_empty() {
                    return Ok(out);
                }
            }
        }
    }

    Ok(suggest_montages_offline(project, srt_content, audio_peaks))
}

/// Sends a lightweight probe request to verify the configured AI provider, model, base URL, and key.
pub async fn test_llm_connection(cfg: &AppConfig) -> Result<String> {
    let started = std::time::Instant::now();
    let reply = call_configured_llm(cfg, "Reply with the single word OK.", false).await?;
    let ms = started.elapsed().as_millis();
    let snippet: String = reply.trim().chars().take(40).collect();
    Ok(format!(
        "Connected to {} ({}) in {ms} ms. Reply: {}",
        cfg.llm_provider, cfg.llm_model, snippet
    ))
}

/// Extracts audio with FFmpeg and transcribes it to timed `.srt` via offline `whisper.cpp`
/// or an online OpenAI-compatible Whisper endpoint.
pub async fn transcribe_video_to_srt(video_path: &Path, cfg: &AppConfig) -> Result<String> {
    crate::whisper::transcribe_video_to_srt(video_path, cfg).await
}

/// Formats a timestamped `[MM:SS] text` digest of the full `.SRT` transcript within `max_chars`
/// so AI chaptering and SEO prompts see beginning, middle, and ending rather than truncating early.
pub fn build_sampled_srt_for_llm(srt_content: &str, max_chars: usize) -> String {
    let cues = crate::captions::parse_srt(srt_content);
    if cues.is_empty() || max_chars == 0 {
        return String::new();
    }

    let formatted: Vec<String> = cues
        .iter()
        .filter_map(|c| {
            let clean = c.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if clean.is_empty() {
                None
            } else {
                Some(format!(
                    "[{}] {}",
                    format_youtube_timestamp(c.start_sec),
                    clean
                ))
            }
        })
        .collect();

    if formatted.is_empty() {
        return String::new();
    }

    let full = formatted.join("\n");
    if full.len() <= max_chars {
        return full;
    }

    let n = formatted.len();
    let tail_start = n.saturating_sub(2);
    let mut tail_lines: Vec<&str> = Vec::new();
    let mut tail_bytes = 0usize;
    for line in &formatted[tail_start..] {
        let extra = if tail_lines.is_empty() { 0 } else { 1 };
        if tail_bytes + extra + line.len() <= max_chars / 2 {
            tail_bytes += extra + line.len();
            tail_lines.push(line.as_str());
        }
    }

    let head_budget = if tail_lines.is_empty() {
        max_chars
    } else {
        max_chars.saturating_sub(tail_bytes + 1)
    };

    let head_limit = tail_start;
    let avg_line_len = (full.len() / n).max(24);
    let est_slots = (head_budget / avg_line_len).max(2).min(head_limit);
    let mut picked_indices: Vec<usize> = Vec::new();
    if head_limit > 0 {
        picked_indices.push(0);
    }
    if est_slots > 1 && head_limit > 1 {
        for slot in 1..est_slots {
            let idx = (slot * head_limit) / est_slots;
            if idx < head_limit && !picked_indices.contains(&idx) {
                picked_indices.push(idx);
            }
        }
    }
    picked_indices.sort_unstable();

    let mut out = String::new();
    for idx in picked_indices {
        let line = &formatted[idx];
        let needed = if out.is_empty() {
            line.len()
        } else {
            line.len() + 1
        };
        if out.len() + needed > head_budget {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    for line in tail_lines {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

fn clean_offline_chapter_title(raw: &str, fallback_title: &str) -> String {
    let first_clause = raw
        .split(['.', '?', '!', '\n', ';'])
        .next()
        .unwrap_or(raw)
        .replace(" — ", ", ")
        .replace('—', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = first_clause
        .trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
        .to_string();
    if trimmed.chars().count() < 4 {
        return fallback_title.to_string();
    }
    if trimmed.chars().count() <= 48 {
        trimmed
    } else {
        truncate_on_word_boundary(&trimmed, 48)
            .trim_end_matches("...")
            .trim()
            .to_string()
    }
}

/// Generates YouTube-compliant chapter markers offline from timed `.SRT` cues when no LLM is available.
pub fn detect_chapters_from_srt_offline(
    srt_content: &str,
    total_dur: f64,
    is_en: bool,
) -> Vec<ChapterMarker> {
    let cues = crate::captions::parse_srt(srt_content);
    if cues.is_empty() || total_dur < 35.0 {
        return Vec::new();
    }
    let effective_total = total_dur.max(cues.last().map(|c| c.end_sec).unwrap_or(0.0));
    let target = ((effective_total / 55.0).round() as usize)
        .clamp(3, 8)
        .min(cues.len());
    if target < 2 {
        return Vec::new();
    }

    let mut anchors: Vec<usize> = vec![0];
    let mut last_start = 0.0_f64;

    for k in 1..target {
        let target_sec = effective_total * (k as f64 / target as f64);
        if let Some((idx, cue)) = cues.iter().enumerate().skip(1).find(|(idx, c)| {
            *idx > *anchors.last().unwrap_or(&0)
                && c.start_sec >= target_sec.max(last_start + 15.0)
                && c.start_sec <= effective_total - 10.0
        }) {
            anchors.push(idx);
            last_start = cue.start_sec;
        }
    }

    if anchors.len() < 2 {
        return Vec::new();
    }

    let mut chapters = Vec::with_capacity(anchors.len());
    for (i, &cue_idx) in anchors.iter().enumerate() {
        let next_idx = anchors.get(i + 1).copied().unwrap_or(cues.len());
        let start_sec = if i == 0 {
            0.0
        } else {
            cues[cue_idx].start_sec
        };
        let end_sec = if i + 1 < anchors.len() {
            cues[next_idx].start_sec
        } else {
            effective_total
        };
        let excerpt = cues[cue_idx..next_idx]
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        let fallback = if i == 0 {
            if is_en {
                "Introduction"
            } else {
                "Pembukaan"
            }
        } else if is_en {
            "Key Discussion"
        } else {
            "Pembahasan Utama"
        };
        let title = if i == 0 {
            let candidate = clean_offline_chapter_title(&cues[cue_idx].text, fallback);
            if candidate.split_whitespace().count() >= 2 {
                candidate
            } else {
                fallback.to_string()
            }
        } else {
            clean_offline_chapter_title(&cues[cue_idx].text, fallback)
        };

        chapters.push(ChapterMarker {
            index: i + 1,
            start_sec,
            end_sec,
            title,
            narration_excerpt: if excerpt.is_empty() {
                None
            } else {
                Some(truncate_on_word_boundary(&excerpt, 240))
            },
        });
    }

    chapters
}

fn sanitize_chapters(raw_items: &[serde_json::Value], total_dur: f64) -> Vec<ChapterMarker> {
    let mut pairs: Vec<(f64, String)> = Vec::new();
    for item in raw_items {
        let Some(start) = item["start_sec"].as_f64() else {
            continue;
        };
        if !start.is_finite() || start < 0.0 || start >= total_dur {
            continue;
        }
        let raw_title = item["title"]
            .as_str()
            .unwrap_or("")
            .trim()
            .replace(" — ", ", ")
            .replace('—', "-")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if raw_title.is_empty() {
            continue;
        }
        let clean_title = if raw_title.chars().count() > 68 {
            truncate_on_word_boundary(&raw_title, 68)
                .trim_end_matches("...")
                .trim()
                .to_string()
        } else {
            raw_title
        };
        if !clean_title.is_empty() {
            pairs.push((start, clean_title));
        }
    }

    if pairs.is_empty() {
        return Vec::new();
    }

    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    pairs[0].0 = 0.0;

    let mut filtered: Vec<(f64, String)> = Vec::new();
    for (idx, (start, title)) in pairs.into_iter().enumerate() {
        if idx == 0 {
            filtered.push((0.0, title));
        } else if let Some(prev) = filtered.last() {
            if start - prev.0 >= 10.0 {
                filtered.push((start, title));
            }
        }
    }

    let len = filtered.len();
    let mut out = Vec::with_capacity(len);
    for (i, (start, title)) in filtered.iter().enumerate() {
        let end = filtered
            .get(i + 1)
            .map(|(s, _)| *s)
            .unwrap_or(total_dur)
            .max(*start + 1.0);
        out.push(ChapterMarker {
            index: i + 1,
            start_sec: *start,
            end_sec: end,
            title: title.clone(),
            narration_excerpt: None,
        });
    }
    out
}

fn populate_chapter_excerpts(chapters: &mut [ChapterMarker], srt_content: &str) {
    let cues = crate::captions::parse_srt(srt_content);
    if cues.is_empty() {
        return;
    }
    for ch in chapters.iter_mut() {
        let text = cues
            .iter()
            .filter(|c| c.start_sec >= ch.start_sec && c.start_sec < ch.end_sec)
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !clean.is_empty() {
            ch.narration_excerpt = Some(truncate_on_word_boundary(&clean, 240));
        }
    }
}

/// Detects meaningful timestamped YouTube chapters from `.SRT` using configured LLM,
/// falling back cleanly to structured offline SRT segmentation if LLM is unconfigured/fails.
pub async fn detect_chapters_from_srt(
    project: &ProjectImport,
    srt_content: &str,
    cfg: &AppConfig,
) -> Result<Vec<ChapterMarker>> {
    let cues = crate::captions::parse_srt(srt_content);
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| cues.last().map(|c| c.end_sec))
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0);
    let is_en = cfg.default_language.eq_ignore_ascii_case("en")
        || cfg.ui_language.eq_ignore_ascii_case("en");
    let sampled = build_sampled_srt_for_llm(srt_content, 12_000);
    if sampled.is_empty() || total_dur < 35.0 {
        return Ok(project.chapters.clone());
    }

    let lang_hint = if is_en {
        "Write chapter titles in concise, natural English (2-6 words each, never use em-dash '—')."
    } else {
        "Tulis judul bab dalam Bahasa Indonesia alami singkat (2-6 kata, jangan pernah pakai tanda em-dash '—')."
    };
    let prompt = format!(
        "You are an expert YouTube video editor creating clickable YouTube chapters.\n\
         Video topic: {}\n\
         Total duration: {:.1} seconds.\n\
         {lang_hint}\n\
         Timestamped transcript:\n{sampled}\n\n\
         Segment the entire video into 3 to 8 clear topic chapters covering 00:00 through the conclusion.\n\
         Rules: first chapter MUST start at start_sec: 0, timestamps must increase monotonically, and each chapter must be at least 15 seconds apart.\n\
         Return STRICT JSON ONLY:\n\
         {{\"chapters\": [{{\"start_sec\": 0, \"title\": \"Opening Hook\"}}]}}",
        project.name, total_dur
    );

    if let Ok(raw) = call_configured_llm(cfg, &prompt, true).await {
        let cleaned = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(cleaned) {
            if let Some(arr) = val["chapters"].as_array() {
                let mut chapters = sanitize_chapters(arr, total_dur);
                if chapters.len() >= 2 {
                    populate_chapter_excerpts(&mut chapters, srt_content);
                    return Ok(chapters);
                }
            }
        }
    }

    let offline = detect_chapters_from_srt_offline(srt_content, total_dur, is_en);
    if offline.len() >= 2 {
        Ok(offline)
    } else {
        Ok(project.chapters.clone())
    }
}

/// Optional LLM packaging enhancer (Gemini / OpenAI / OpenAI-Compatible / Anthropic).
pub async fn enhance_seo_with_llm(
    project: &ProjectImport,
    base: &SeoPackage,
    cfg: &AppConfig,
) -> Result<SeoPackage> {
    let style_block = if cfg.brand_ai_instructions.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\nBrand tone instructions: {}\n",
            cfg.brand_ai_instructions.trim()
        )
    };

    let cues = crate::captions::parse_srt(&base.srt_subtitles);
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| cues.last().map(|c| c.end_sec))
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0);
    let is_en = cfg.default_language.eq_ignore_ascii_case("en")
        || cfg.ui_language.eq_ignore_ascii_case("en");
    let sampled_srt = build_sampled_srt_for_llm(&base.srt_subtitles, 12_000);
    let transcript_block = if !sampled_srt.is_empty() {
        format!("Timestamped transcript:\n{sampled_srt}")
    } else {
        format!(
            "Narration excerpt: {}",
            project.narration_text.chars().take(6000).collect::<String>()
        )
    };

    let needs_chapters = project.chapters.len() <= 1 && !sampled_srt.is_empty() && total_dur >= 35.0;
    let chapters_instruction = if needs_chapters {
        format!(
            "Existing chapters only contain a single placeholder. Derive 3 to 8 accurate YouTube chapters across the full {:.0}s timeline from the [MM:SS] transcript above, put them in JSON `chapters`: [{{\"start_sec\": 0, \"title\": \"...\"}}], AND list those exact `MM:SS Title` lines inside `youtube_description`.",
            total_dur
        )
    } else {
        format!(
            "Existing chapters:\n{}\nPreserve these exact chapter timestamps in `youtube_description`.",
            build_chapters_block(&project.chapters)
        )
    };
    let lang_rule = if is_en {
        "Write all titles, descriptions, tags, captions, and Threads copy in natural English (never use em-dash '—')."
    } else {
        "Tulis semua judul, deskripsi, tag, caption, dan Threads dalam Bahasa Indonesia alami (jangan pernah pakai em-dash '—')."
    };

    let prompt = format!(
        "You are an expert YouTube & short-form content strategist.\n\
        Topic: {}\n\
        Total duration: {:.1} seconds.\n\
        {lang_rule}\n\
        {transcript_block}\n\
        {chapters_instruction}{style_block}\n\
        Return ONLY valid JSON (never use em-dash '—') with keys:\n\
        - primary_title (string, 42-62 chars, high curiosity without clickbait)\n\
        - alt_titles (array of 3 strings)\n\
        - chapters (optional array of {{\"start_sec\": number, \"title\": string}} starting at 0)\n\
        - youtube_description (string summarizing video value + full timestamped chapters list + hashtags)\n\
        - youtube_tags (array of 12-18 relevant search tags, total <= 480 chars)\n\
        - instagram_caption (string <= 1500 chars with 4-5 niche hashtags)\n\
        - tiktok_caption (string <= 300 chars with strong SEO hook + 4 hashtags)\n\
        - facebook_caption (string with discussion question)\n\
        - threads_post (string <= 480 chars conversational insight + 1 open question, no em-dash)",
        project.name,
        total_dur,
    );

    let raw_text = call_configured_llm(cfg, &prompt, true).await?;
    let cleaned = extract_json_object(&raw_text);
    let parsed: serde_json::Value = serde_json::from_str(cleaned)?;

    let sanitize = |s: &str| s.trim().replace(" — ", ", ").replace('—', ", ");

    let mut out = base.clone();
    let mut final_chapters = project.chapters.clone();
    if needs_chapters {
        let mut parsed_chaps = parsed["chapters"]
            .as_array()
            .map(|arr| sanitize_chapters(arr, total_dur))
            .unwrap_or_default();
        if parsed_chaps.len() >= 2 {
            populate_chapter_excerpts(&mut parsed_chaps, &base.srt_subtitles);
            final_chapters = parsed_chaps;
        } else {
            let offline = detect_chapters_from_srt_offline(&base.srt_subtitles, total_dur, is_en);
            if offline.len() >= 2 {
                final_chapters = offline;
            }
        }
    }
    out.chapters = if final_chapters.is_empty() {
        None
    } else {
        Some(final_chapters.clone())
    };

    if let Some(t) = parsed["primary_title"].as_str() {
        out.primary_title = sanitize(t);
    }
    let mut titles = vec![out.primary_title.clone()];
    if let Some(arr) = parsed["alt_titles"].as_array() {
        for v in arr {
            if let Some(s) = v.as_str() {
                let clean = sanitize(s);
                if !clean.is_empty() && !titles.iter().any(|x| x == &clean) {
                    titles.push(clean);
                }
            }
        }
    }
    out.title_variants = titles.iter().map(|t| score_title(t)).collect();
    out.title_variants.sort_by_key(|t| std::cmp::Reverse(t.score));

    if let Some(d) = parsed["youtube_description"].as_str() {
        let mut desc = sanitize(d);
        if final_chapters.len() >= 2 && !desc.contains("00:00") {
            let header = if is_en { "Chapters:" } else { "Daftar Bab:" };
            desc.push_str(&format!("\n\n{header}\n{}", build_chapters_block(&final_chapters)));
        }
        let footer = cfg.brand_youtube_footer.trim();
        if !footer.is_empty() && !desc.contains(footer) {
            desc.push_str("\n\n");
            desc.push_str(footer);
        }
        out.youtube_description = desc;
    }
    if let Some(arr) = parsed["youtube_tags"].as_array() {
        let mut tags: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        for raw_tag in cfg.brand_default_tags.split(',') {
            let tag = raw_tag.trim();
            if !tag.is_empty() {
                tags.push(tag.to_string());
            }
        }
        if !tags.is_empty() {
            out.youtube_tags = trim_youtube_tags(tags);
            out.youtube_tags_char_count = youtube_tags_char_count(&out.youtube_tags);
        }
    }
    if let Some(c) = parsed["instagram_caption"].as_str() {
        out.instagram_caption = sanitize(c);
    }
    if let Some(c) = parsed["tiktok_caption"].as_str() {
        out.tiktok_caption = sanitize(c);
    }
    if let Some(c) = parsed["facebook_caption"].as_str() {
        out.facebook_caption = sanitize(c);
    }
    if let Some(c) = parsed["threads_post"].as_str() {
        out.threads_post = sanitize(c).chars().take(500).collect();
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_linter_scores_good_indonesian_title_high() {
        let good = score_title("Apa yang Terjadi pada Otak Jika Tidak Tidur 24 Jam?");
        let spam = score_title("WOW GILA BANGET!!! TIDAK TIDUR 24 JAM BIKIN KAGET!!!");
        assert!(good.score >= 85);
        assert!(spam.score < good.score);
        assert!(!good.mobile_truncated);
    }

    #[test]
    fn youtube_tags_budget_respects_500_char_cap() {
        let tags: Vec<String> = (0..60)
            .map(|i| format!("tag edukasi sains {i}"))
            .collect();
        let trimmed = trim_youtube_tags(tags);
        assert!(youtube_tags_char_count(&trimmed) <= YOUTUBE_TAGS_MAX_CHARS);
        assert!(!trimmed.is_empty());
    }

    #[test]
    fn chapters_and_srt_generation_start_at_zero() {
        let chaps = vec![
            ChapterMarker {
                index: 1,
                start_sec: 0.2,
                end_sec: 20.5,
                title: "Premis & Hook".into(),
                narration_excerpt: Some("Bayangkan kamu bangun pagi. Lalu begadang semalaman.".into()),
            },
            ChapterMarker {
                index: 2,
                start_sec: 21.8,
                end_sec: 46.0,
                title: "Adenosin & Kafein".into(),
                narration_excerpt: Some("Adenosin terus menumpuk di otak.".into()),
            },
        ];
        let block = build_chapters_block(&chaps);
        assert!(block.starts_with("00:00 Premis & Hook"));
        assert!(block.contains("00:22 Adenosin & Kafein"));

        let srt = build_srt_from_chapters(&chaps);
        assert!(srt.contains("00:00:00,200 -->"));
        assert!(srt.contains("Adenosin terus menumpuk di otak"));
    }

    #[test]
    fn openai_compatible_url_and_json_extract_helpers() {
        assert_eq!(
            resolve_openai_chat_url("https://openrouter.ai/api/v1/").unwrap(),
            "https://openrouter.ai/api/v1/chat/completions"
        );
        assert_eq!(
            resolve_openai_chat_url("https://api.groq.com/openai/v1/chat/completions").unwrap(),
            "https://api.groq.com/openai/v1/chat/completions"
        );
        assert_eq!(
            resolve_openai_models_url("https://openrouter.ai/api/v1/chat/completions").unwrap(),
            "https://openrouter.ai/api/v1/models"
        );
        assert_eq!(
            resolve_openai_models_url("http://127.0.0.1:11434/v1").unwrap(),
            "http://127.0.0.1:11434/v1/models"
        );
        assert!(is_localhost_url("http://127.0.0.1:11434/v1"));
        assert_eq!(
            extract_json_object("Here is the JSON:\n```json\n{\"primary_title\":\"Halo\"}\n```"),
            "{\"primary_title\":\"Halo\"}"
        );
    }

    #[test]
    fn offline_chapter_detection_splits_timed_srt_into_valid_youtube_chapters() {
        let mut srt = String::new();
        let topics = [
            "Jam pertama tidak tidur tubuh masih terasa normal.",
            "Setelah delapan belas jam koordinasi mata dan tangan mulai turun.",
            "Dua puluh empat jam tanpa tidur memicu mikrotidur mendadak.",
            "Kortisol naik tajam membuat emosi mudah tersinggung.",
            "Cara paling aman memulihkan ritme sirkadian setelah begadang.",
        ];
        for i in 0..25usize {
            let s = i * 12;
            let e = s + 10;
            let topic = topics[i / 5];
            srt.push_str(&format!(
                "{}\n{} --> {}\n{} Kalimat tambahan segmen {i}.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time(e as f64),
                topic
            ));
        }

        let chaps = detect_chapters_from_srt_offline(&srt, 300.0, false);
        assert!(chaps.len() >= 3, "expected >= 3 chapters, got {}", chaps.len());
        assert_eq!(chaps[0].start_sec, 0.0);
        for w in chaps.windows(2) {
            assert!(w[1].start_sec - w[0].start_sec >= 15.0);
        }
        let block = build_chapters_block(&chaps);
        assert!(block.starts_with("00:00 "));
        assert!(block.lines().count() >= 3);
    }

    #[test]
    fn sampled_srt_covers_full_timeline_within_budget() {
        let mut srt = String::new();
        for i in 0..80usize {
            let s = i * 10;
            let e = s + 8;
            srt.push_str(&format!(
                "{}\n{} --> {}\nPenjelasan rinci bagian {i} tentang efek kurang tidur pada otak.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time(e as f64),
            ));
        }

        let sampled = build_sampled_srt_for_llm(&srt, 1200);
        assert!(sampled.len() <= 1200);
        assert!(sampled.contains("[00:00]"));
        assert!(sampled.contains("[13:10]"));
    }

    #[test]
    fn offline_highlight_montage_generates_valid_non_empty_plans() {
        let mut srt = String::new();
        for i in 0..12usize {
            let s = i * 8;
            srt.push_str(&format!(
                "{}\n{} --> {}\nPoin menarik segmen {i} tentang tidur dan otak.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time((s + 7) as f64)
            ));
        }
        let proj = ProjectImport {
            id: "test-montage".into(),
            name: "Tes Montage".into(),
            root_dir: ".".into(),
            master_video_path: None,
            share_video_path: None,
            narration_text: String::new(),
            chapters: vec![],
            recommended_clips: vec![],
            probe: Some(crate::models::VideoProbe {
                path: "x.mp4".into(),
                width: 1920,
                height: 1080,
                duration_sec: 100.0,
                fps: 30.0,
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                size_bytes: 1000,
                bitrate_kbps: 2000,
            }),
            created_at: Utc::now(),
        };
        let peaks = vec![
            AudioPeak { time_sec: 18.0, rms_db: -11.0 },
            AudioPeak { time_sec: 64.0, rms_db: -9.5 },
            AudioPeak { time_sec: 88.0, rms_db: -10.2 },
        ];
        let plans = suggest_montages_offline(&proj, &srt, &peaks);
        assert!(plans.len() >= 2);
        for plan in &plans {
            assert!(plan.segments.len() >= 2);
            for seg in &plan.segments {
                assert!(seg.end_sec > seg.start_sec + 2.0);
                assert!(seg.end_sec <= 100.0);
            }
        }
    }
}
