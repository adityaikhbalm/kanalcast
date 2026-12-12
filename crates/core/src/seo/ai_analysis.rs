use super::llm::{call_configured_llm, extract_json_object};
use super::utterances::{
    build_utterances_from_transcript, complete_utterance_boundaries, parse_utterance_id_val,
    refine_segment_with_pauses, snap_sec_range_to_utterances, TranscriptUtterance,
};
use super::packaging::{
    build_chapters_block, format_youtube_timestamp, is_generic_filename_label,
    score_title_localized, suggest_clips, trim_youtube_tags, truncate_on_word_boundary,
    youtube_tags_char_count,
};
use crate::config::AppConfig;
use crate::error::Result;
use crate::models::{
    AudioPeak, ChapterMarker, ClipPreset, ExcludedRange, ProjectImport, SeoPackage, WordTimestamp,
};

pub(super) fn resolve_content_is_english(cfg: &AppConfig) -> bool {
    let dl = cfg.default_language.trim();
    if dl.eq_ignore_ascii_case("en") {
        true
    } else if dl.eq_ignore_ascii_case("id") {
        false
    } else {
        cfg.ui_language.eq_ignore_ascii_case("en")
    }
}

/// AI Viral Auto-Clipper: inspects timestamped `.SRT` transcript cues (or chapter excerpts)
/// across the ENTIRE video using overlapping utterance windows plus audio energy peaks & silences,
/// selecting 3-6 standalone high-retention moments (18s-65s) locked to complete sentences.
pub async fn detect_ai_viral_clips(
    project: &ProjectImport,
    srt_content: &str,
    cfg: &AppConfig,
) -> Result<Vec<ClipPreset>> {
    detect_ai_viral_clips_with_peaks(project, srt_content, &[], cfg).await
}

fn build_overlapping_utterance_chunks(
    utterances: &[TranscriptUtterance],
    max_chars: usize,
    max_chunks: usize,
    overlap: usize,
) -> Vec<(f64, f64, String)> {
    if utterances.is_empty() || max_chars == 0 || max_chunks == 0 {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut start = 0usize;
    let n = utterances.len();
    while start < n && chunks.len() < max_chunks {
        let mut cur = String::new();
        let mut end = start;
        while end < n {
            let line = format!(
                "u{} [{:.1}-{:.1}s] {}",
                utterances[end].id,
                utterances[end].start_sec,
                utterances[end].end_sec,
                utterances[end].text
            );
            if !cur.is_empty() && cur.chars().count() + line.chars().count() + 1 > max_chars {
                break;
            }
            if !cur.is_empty() {
                cur.push('\n');
            }
            cur.push_str(&line);
            end += 1;
        }
        if end == start {
            end += 1;
        }
        chunks.push((
            utterances[start].start_sec,
            utterances[end - 1].end_sec,
            cur,
        ));
        if end >= n {
            break;
        }
        let step = (end - start).saturating_sub(overlap).max(1);
        start += step;
    }
    chunks
}

fn range_overlaps_heavily(a_start: f64, a_end: f64, b_start: f64, b_end: f64) -> bool {
    if !a_start.is_finite() || !a_end.is_finite() || !b_start.is_finite() || !b_end.is_finite() {
        return false;
    }
    let overlap_s = a_start.max(b_start);
    let overlap_e = a_end.min(b_end);
    if overlap_e <= overlap_s {
        return false;
    }
    let overlap = overlap_e - overlap_s;
    let min_len = (a_end - a_start).min(b_end - b_start).max(1.0);
    overlap / min_len >= 0.35 || (a_start - b_start).abs() < 15.0
}

pub(super) fn clips_overlap_heavily(a: &ClipPreset, b: &ClipPreset) -> bool {
    range_overlaps_heavily(a.start_sec, a.end_sec, b.start_sec, b.end_sec)
}

fn overlaps_excluded_ranges(start_sec: f64, end_sec: f64, excluded: &[&ExcludedRange]) -> bool {
    excluded
        .iter()
        .any(|ex| range_overlaps_heavily(start_sec, end_sec, ex.start_sec, ex.end_sec))
}

fn format_excluded_ranges_hint(
    chunk_start: f64,
    chunk_end: f64,
    valid_excluded: &[&ExcludedRange],
) -> String {
    if valid_excluded.is_empty() {
        return String::new();
    }
    let mut relevant: Vec<&ExcludedRange> = valid_excluded
        .iter()
        .copied()
        .filter(|ex| ex.end_sec >= chunk_start - 15.0 && ex.start_sec <= chunk_end + 15.0)
        .collect();
    if relevant.is_empty() {
        relevant = valid_excluded.iter().copied().take(12).collect();
    } else if relevant.len() > 12 {
        relevant.truncate(12);
    }
    let lines: Vec<String> = relevant
        .into_iter()
        .map(|ex| {
            let range = format!(
                "- {}-{}",
                format_youtube_timestamp(ex.start_sec),
                format_youtube_timestamp(ex.end_sec)
            );
            if let Some(lbl) = ex.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                format!("{range} ({})", truncate_on_word_boundary(lbl, 48))
            } else {
                range
            }
        })
        .collect();
    format!(
        "\nALREADY SELECTED OR DISMISSED RANGES (DO NOT REPEAT OR OVERLAP THESE):\n{}\nFind FRESH, DIFFERENT viral moments and narrative angles from OTHER parts of the transcript.\n",
        lines.join("\n")
    )
}

pub async fn detect_ai_viral_clips_with_peaks(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
    cfg: &AppConfig,
) -> Result<Vec<ClipPreset>> {
    detect_ai_viral_clips_detailed(project, srt_content, None, audio_peaks, &[], cfg).await
}

/// Detailed AI Viral Auto-Clipper with Whisper word timestamps + acoustic pause snapping.
pub async fn detect_ai_viral_clips_detailed(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
    cfg: &AppConfig,
) -> Result<Vec<ClipPreset>> {
    detect_ai_viral_clips_with_exclusions(
        project,
        srt_content,
        words,
        audio_peaks,
        silence_spans,
        &[],
        cfg,
    )
    .await
}

/// Variation-aware AI Viral Auto-Clipper that avoids previously selected or dismissed timestamp ranges.
pub async fn detect_ai_viral_clips_with_exclusions(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
    excluded_ranges: &[ExcludedRange],
    cfg: &AppConfig,
) -> Result<Vec<ClipPreset>> {
    let valid_excluded: Vec<&ExcludedRange> = excluded_ranges
        .iter()
        .filter(|ex| ex.start_sec.is_finite() && ex.end_sec.is_finite() && ex.end_sec > ex.start_sec)
        .collect();

    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(5.0);

    let utterances = build_utterances_from_transcript(srt_content, words, total_dur);

    let chunks: Vec<(f64, f64, String)> = if !utterances.is_empty() {
        build_overlapping_utterance_chunks(&utterances, 9_500, 10, 2)
    } else {
        let mut chap_lines = Vec::new();
        for ch in &project.chapters {
            let excerpt = ch.narration_excerpt.as_deref().unwrap_or("");
            if !excerpt.trim().is_empty() || project.chapters.len() > 1 {
                chap_lines.push(format!(
                    "[{:.1}s-{:.1}s] {}: {}",
                    ch.start_sec, ch.end_sec, ch.title, excerpt
                ));
            }
        }
        if chap_lines.is_empty() {
            Vec::new()
        } else {
            vec![(0.0, total_dur, chap_lines.join("\n"))]
        }
    };

    if chunks.is_empty() && audio_peaks.is_empty() {
        let mut fallback = suggest_clips(&project.chapters, total_dur);
        if !valid_excluded.is_empty() {
            fallback.retain(|c| !overlaps_excluded_ranges(c.start_sec, c.end_sec, &valid_excluded));
        }
        return Ok(fallback);
    }

    let is_en = resolve_content_is_english(cfg);
    let lang_hint = if is_en {
        "Write clip labels and reasons in concise English."
    } else {
        "Tulis label klip dan alasan dalam Bahasa Indonesia singkat tanpa em dash."
    };

    let per_chunk_target = if chunks.len() > 1 { "2 to 3" } else { "3 to 5" };
    let use_utterance_ids = !utterances.is_empty();
    let mut llm_candidates: Vec<ClipPreset> = Vec::new();

    for (chunk_idx, &(chunk_start, chunk_end, ref chunk_text)) in chunks.iter().enumerate() {
        let chunk_peaks: Vec<String> = audio_peaks
            .iter()
            .filter(|p| p.time_sec >= chunk_start - 2.0 && p.time_sec <= chunk_end + 2.0)
            .take(8)
            .map(|p| format!("{:.1}s ({:.1} dB)", p.time_sec, p.rms_db))
            .collect();
        let peaks_hint = if chunk_peaks.is_empty() {
            String::new()
        } else {
            format!(
                "\nHigh-energy audio moments in this segment: {}\n",
                chunk_peaks.join(", ")
            )
        };
        let avoid_hint = format_excluded_ranges_hint(chunk_start, chunk_end, &valid_excluded);

        let prompt = if use_utterance_ids {
            format!(
                "You are an expert short-form viral video editor (YouTube Shorts, TikTok, Instagram Reels).\n\
                 Video title: {}\n\
                 Total video duration: {:.1} seconds. (Segment {}/{}: {:.1}s-{:.1}s)\n\
                 {lang_hint}{peaks_hint}{avoid_hint}\n\
                 Indexed spoken utterances (each `uN` is a complete spoken clause/sentence):\n{chunk_text}\n\n\
                 Select {per_chunk_target} standalone high-retention moments (each ~18 to 65 seconds total).\n\
                 CRITICAL RULES:\n\
                 - NEVER invent raw timestamps. Select ONLY exact utterance IDs (`start_id`, `end_id` from the list above).\n\
                 - Each clip must open with a strong curiosity hook and end cleanly on a complete thought.\n\
                 Return STRICT JSON ONLY:\n\
                 {{\"clips\": [{{\"label\": \"Short hook title\", \"start_id\": \"u1\", \"end_id\": \"u6\", \"score\": 91, \"reason\": \"Why viewers stay until the end\"}}]}}",
                project.name,
                total_dur,
                chunk_idx + 1,
                chunks.len(),
                chunk_start,
                chunk_end
            )
        } else {
            format!(
                "You are an expert short-form viral video editor (YouTube Shorts, TikTok, Instagram Reels).\n\
                 Video title: {}\n\
                 Total video duration: {:.1} seconds. (Transcript segment {}/{})\n\
                 {lang_hint}{peaks_hint}{avoid_hint}\n\
                 Timestamped chapters:\n{chunk_text}\n\n\
                 Select {per_chunk_target} standalone high-retention moments (each 18 to 65 seconds long, never exceeding {:.1}s).\n\
                 Return STRICT JSON ONLY:\n\
                 {{\"clips\": [{{\"label\": \"Short hook title\", \"start_sec\": 12.5, \"end_sec\": 48.0, \"score\": 91, \"reason\": \"Why viewers stay until the end\"}}]}}",
                project.name,
                total_dur,
                chunk_idx + 1,
                chunks.len(),
                total_dur
            )
        };

        let Ok(raw) = call_configured_llm(cfg, &prompt, true).await else {
            if chunk_idx == 0 {
                break;
            }
            continue;
        };

        let json_str = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
            if let Some(arr) = val["clips"].as_array() {
                for (idx, item) in arr.iter().enumerate().take(6) {
                    let resolved = if use_utterance_ids {
                        let by_id = parse_utterance_id_val(&item["start_id"]).map(|sid| {
                            let eid = parse_utterance_id_val(&item["end_id"]).unwrap_or(sid);
                            (sid.saturating_sub(1), eid.saturating_sub(1))
                        });
                        let by_span = by_id.or_else(|| {
                            let s = item["start_sec"].as_f64()?;
                            let e = item["end_sec"].as_f64()?;
                            if !s.is_finite() || !e.is_finite() || e <= s {
                                return None;
                            }
                            snap_sec_range_to_utterances(&utterances, s, e)
                        });
                        by_span.and_then(|(si, ei)| {
                            let (csi, mut cei) = complete_utterance_boundaries(&utterances, si, ei);
                            while cei + 1 < utterances.len()
                                && (utterances[cei].end_sec - utterances[csi].start_sec) < 12.0
                                && (utterances[cei + 1].end_sec - utterances[csi].start_sec) <= 68.0
                            {
                                cei += 1;
                            }
                            let (csi, cei) = complete_utterance_boundaries(&utterances, csi, cei);
                            let (rs, re) = refine_segment_with_pauses(
                                &utterances,
                                csi,
                                cei,
                                silence_spans,
                                total_dur,
                            );
                            let dur = re - rs;
                            if (10.0..=75.0).contains(&dur) {
                                Some((rs, re))
                            } else {
                                None
                            }
                        })
                    } else {
                        let s = item["start_sec"].as_f64().unwrap_or(-1.0);
                        let e = item["end_sec"].as_f64().unwrap_or(-1.0);
                        if s.is_finite() && e.is_finite() && s >= 0.0 && e > s + 8.0 {
                            let start_c = s.clamp(0.0, (total_dur - 8.0).max(0.0));
                            let end_c = e.clamp(start_c + 8.0, (start_c + 75.0).min(total_dur));
                            Some((start_c, end_c))
                        } else {
                            None
                        }
                    };

                    let Some((start_clamped, end_clamped)) = resolved else {
                        continue;
                    };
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
                        start_sec: (start_clamped * 100.0).round() / 100.0,
                        end_sec: (end_clamped * 100.0).round() / 100.0,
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
            if overlaps_excluded_ranges(clip.start_sec, clip.end_sec, &valid_excluded) {
                continue;
            }
            if deduped.iter().any(|existing| clips_overlap_heavily(existing, &clip)) {
                continue;
            }
            clip.id = if valid_excluded.is_empty() {
                format!("ai-clip-{}", deduped.len() + 1)
            } else {
                format!("ai-clip-var-{}", deduped.len() + 1)
            };
            deduped.push(clip);
            if deduped.len() >= 6 {
                break;
            }
        }
        if !deduped.is_empty() {
            return Ok(deduped);
        }
    }

    // Smart offline fallback using sentence-aligned utterance windows + pause snapping.
    if !utterances.is_empty() {
        let mut windows: Vec<(f64, f64, u8, String, bool)> = Vec::new();
        let hook_terms = [
            "?", "ternyata", "rahasia", "kenapa", "mengapa", "bahaya", "fakta", "jangan",
            "kesalahan", "caranya", "tips", "penting", "why", "secret", "mistake", "never",
            "actually", "truth", "how to",
        ];
        for i in 0..utterances.len() {
            let mut end_idx = i;
            while end_idx + 1 < utterances.len()
                && ((utterances[end_idx].end_sec - utterances[i].start_sec) < 22.0
                    || !utterances[end_idx].ends_sentence)
                && (utterances[end_idx + 1].end_sec - utterances[i].start_sec) <= 50.0
            {
                end_idx += 1;
            }
            let (csi, cei) = complete_utterance_boundaries(&utterances, i, end_idx);
            let (start, end) =
                refine_segment_with_pauses(&utterances, csi, cei, silence_spans, total_dur);
            let span = end - start;
            let min_span = if total_dur < 20.0 { 6.0 } else { 14.0 };
            if span < min_span {
                continue;
            }
            let combined = utterances[csi..=cei]
                .iter()
                .map(|u| u.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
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
            let preview = truncate_on_word_boundary(&utterances[csi].text, 46);
            windows.push((start, end.min(total_dur), score, preview, peak_hit));
        }
        windows.sort_by_key(|a| std::cmp::Reverse(a.2));
        let mut picked: Vec<ClipPreset> = Vec::new();
        for (start, end, score, preview, peak_hit) in windows {
            let s_round = (start * 100.0).round() / 100.0;
            let e_round = (end * 100.0).round() / 100.0;
            if overlaps_excluded_ranges(s_round, e_round, &valid_excluded) {
                continue;
            }
            let cand = ClipPreset {
                id: if valid_excluded.is_empty() {
                    format!("transcript-clip-{}", picked.len() + 1)
                } else {
                    format!("transcript-clip-var-{}", picked.len() + 1)
                },
                label: format!("Clip {}: {preview}", picked.len() + 1),
                start_sec: s_round,
                end_sec: e_round,
                reason: if peak_hit {
                    "Selected from high-energy vocal peak + complete sentence boundaries.".into()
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

    // Pure audio-peak fallback sorted descending by energy (loudest peaks first).
    if !audio_peaks.is_empty() {
        let mut peaks_by_energy = audio_peaks.to_vec();
        peaks_by_energy.sort_by(|a, b| {
            b.rms_db
                .partial_cmp(&a.rms_db)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut picked = Vec::new();
        for peak in peaks_by_energy {
            let s = (peak.time_sec - 8.0).max(0.0);
            let e = (s + 35.0).min(total_dur);
            if e - s < 8.0 {
                continue;
            }
            let s_round = (s * 10.0).round() / 10.0;
            let e_round = (e * 10.0).round() / 10.0;
            if overlaps_excluded_ranges(s_round, e_round, &valid_excluded) {
                continue;
            }
            let next_num = picked.len() + 1;
            let cand = ClipPreset {
                id: if valid_excluded.is_empty() {
                    format!("audio-peak-{next_num}")
                } else {
                    format!("audio-peak-var-{next_num}")
                },
                label: format!(
                    "Audio Highlight #{next_num} ({})",
                    format_youtube_timestamp(peak.time_sec)
                ),
                start_sec: s_round,
                end_sec: e_round,
                reason: format!(
                    "Strong audio energy peak ({:.1} dB) detected around {}.",
                    peak.rms_db,
                    format_youtube_timestamp(peak.time_sec)
                ),
                score: Some(80),
                ..ClipPreset::default()
            };
            if picked.iter().any(|p| clips_overlap_heavily(p, &cand)) {
                continue;
            }
            picked.push(cand);
            if picked.len() >= 4 {
                break;
            }
        }
        if !picked.is_empty() {
            return Ok(picked);
        }
    }

    let mut fallback = suggest_clips(&project.chapters, total_dur);
    if !valid_excluded.is_empty() {
        fallback.retain(|c| !overlaps_excluded_ranges(c.start_sec, c.end_sec, &valid_excluded));
    }
    Ok(fallback)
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
        .replace(" \u{2014} ", ", ")
        .replace('\u{2014}', "-")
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

pub(super) fn sanitize_chapters(raw_items: &[serde_json::Value], total_dur: f64) -> Vec<ChapterMarker> {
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
            .replace(" \u{2014} ", ", ")
            .replace('\u{2014}', "-")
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
    if pairs[0].0 > 15.0 {
        pairs.insert(0, (0.0, "Intro".to_string()));
    } else {
        pairs[0].0 = 0.0;
    }

    let mut filtered: Vec<(f64, String)> = Vec::new();
    for (idx, (start, title)) in pairs.into_iter().enumerate() {
        if idx == 0 {
            filtered.push((0.0, title));
        } else if let Some(prev) = filtered.last() {
            if start - prev.0 >= 10.5 && (total_dur - start >= 10.0 || filtered.len() < 3) {
                filtered.push((start, title));
            }
        }
    }

    let len = filtered.len();
    let mut out = Vec::with_capacity(len);
    for (i, (start, title)) in filtered.iter().enumerate() {
        let raw_end = filtered.get(i + 1).map(|(s, _)| *s).unwrap_or(total_dur);
        let end = raw_end.min(total_dur).max(*start + 1.0);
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
    let is_en = resolve_content_is_english(cfg);
    let sampled = build_sampled_srt_for_llm(srt_content, 18_000);
    if sampled.is_empty() || total_dur < 35.0 {
        return Ok(project.chapters.clone());
    }

    let lang_hint = if is_en {
        "Write chapter titles in crisp, natural English (3-7 words each, specific and intriguing, grounded strictly in the spoken transcript, avoid generic labels like 'Introduction' or 'Conclusion', zero buzzwords, never use em dash)."
    } else {
        "Tulis judul bab dalam Bahasa Indonesia alami yang spesifik dan memicu rasa ingin tahu (3-7 kata per bab, berdasar isi pembicaraan di transkrip, hindari judul generik seperti 'Pembukaan' atau 'Penutup', tanpa buzzword klise, jangan pakai em dash)."
    };
    let file_note = if is_generic_filename_label(&project.name) {
        "(generic filename, ignore completely)".to_string()
    } else {
        project.name.clone()
    };
    let prompt = format!(
        "You are an expert YouTube video editor creating topic chapters directly from a spoken video transcript.\n\
         Episode/project topic reference (use only to understand overarching subject): {file_note}\n\
         Total duration: {:.1} seconds.\n\
         {lang_hint}\n\
         Timestamped transcript:\n{sampled}\n\n\
         Segment the entire video into 3 to 8 concrete topic chapters covering 00:00 through the conclusion, ensuring middle and late sections are accurately represented.\n\
         Rules: first chapter MUST start at start_sec: 0, timestamps must increase monotonically, and each chapter must be at least 15 seconds apart.\n\
         Return STRICT JSON ONLY:\n\
         {{\"chapters\": [{{\"start_sec\": 0, \"title\": \"Specific Segment Topic\"}}]}}",
        total_dur
    );

    let min_chaps = if total_dur >= 45.0 { 3 } else { 2 };
    if let Ok(raw) = call_configured_llm(cfg, &prompt, true).await {
        let cleaned = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(cleaned) {
            if let Some(arr) = val["chapters"].as_array() {
                let mut chapters = sanitize_chapters(arr, total_dur);
                if chapters.len() >= min_chaps {
                    populate_chapter_excerpts(&mut chapters, srt_content);
                    return Ok(chapters);
                }
            }
        }
    }

    let offline = detect_chapters_from_srt_offline(srt_content, total_dur, is_en);
    if offline.len() >= min_chaps {
        Ok(offline)
    } else {
        Ok(project.chapters.clone())
    }
}

pub(super) fn build_seo_enhance_prompt(
    project: &ProjectImport,
    base: &SeoPackage,
    cfg: &AppConfig,
) -> (String, f64, bool) {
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
    let is_en = resolve_content_is_english(cfg);
    let sampled_srt = build_sampled_srt_for_llm(&base.srt_subtitles, 22_000);
    let transcript_block = if !sampled_srt.is_empty() {
        format!("PRIMARY SOURCE OF TRUTH - Timestamped Spoken Transcript:\n{sampled_srt}")
    } else if !project.narration_text.trim().is_empty() {
        format!(
            "PRIMARY SOURCE OF TRUTH - Spoken Narration Transcript:\n{}",
            project.narration_text.chars().take(12_000).collect::<String>()
        )
    } else {
        "No transcript available yet; rely cautiously on existing chapter markers without inventing details.".into()
    };

    let is_long_form = total_dur >= 180.0;
    let can_refine_chapters = !sampled_srt.is_empty() && total_dur >= 35.0;
    let chapters_instruction = if can_refine_chapters {
        format!(
            "CHAPTERS: Derive 3 to 8 concrete, intriguing YouTube chapters (3-7 words each, no generic 'Pembukaan'/'Introduction'/'Penutup') covering 0..{:.0}s directly from the [MM:SS] spoken transcript (beginning, middle, and ending). Return them in JSON `chapters`: [{{\"start_sec\": 0, \"title\": \"...\"}}] AND include those exact `MM:SS Title` lines inside `youtube_description`.",
            total_dur
        )
    } else {
        format!(
            "Existing chapters:\n{}\nPreserve these exact chapter timestamps in `youtube_description`.",
            build_chapters_block(&project.chapters)
        )
    };
    let lang_rule = if is_en {
        "Write all titles, descriptions, chapters, tags, Shorts copy, captions, and Threads copy in crisp, natural human English (never use em dash)."
    } else {
        "Tulis semua judul, deskripsi, daftar bab, tag, teks Shorts, caption, dan Threads dalam Bahasa Indonesia alami seperti kreator manusia (jangan pernah pakai em dash)."
    };

    let is_generic_name = is_generic_filename_label(&project.name);
    let topic_context_block = if is_generic_name {
        format!(
            "Source filename/project label (LOW PRIORITY reference only; ignore completely because it is a generic camera/draft filename): {}",
            project.name
        )
    } else {
        format!(
            "CORE EPISODE TOPIC / PROJECT NAME: \"{}\"\n\
             IMPORTANT TOPIC RULE: This project name represents the creator's overarching subject/search theme. Keep its main search keywords (for example core nouns/subjects like UFO, AI, etc. when consistent with the transcript) visible in `primary_title`, `alt_titles`, the opening 150 chars of `youtube_description`, and `youtube_tags` so viewers searching that main topic can find the video. Do NOT copy raw formatting like underscores or 'MASTER', and do NOT drop the main subject for an overly obscure detail.",
            project.name
        )
    };
    let desc_spec = if is_long_form {
        "youtube_description (string: Paragraph 1 = 2 punchy SEO hook sentences placing the core topic keywords in the first 150 chars without spoiling the ending; Paragraph 2 = 3-4 engaging sentences summarizing key facts/mysteries from the transcript + 1 open discussion question; followed by the `MM:SS` chapters list and 3-5 niche hashtags)"
    } else {
        "youtube_description (string: 2-3 tight summary sentences placing core search keywords upfront + chapters list if applicable + 3-4 relevant hashtags)"
    };

    let prompt = format!(
        "You are an experienced human YouTube & short-form strategist writing high-CTR, search-discoverable metadata strictly grounded in the spoken video content.\n\n\
         {topic_context_block}\n\n\
         {transcript_block}\n\n\
         Total duration: {:.1} seconds.\n\
         {lang_rule}{style_block}\n\
         STRICT ANTI-SLOP, ANTI-SPOILER & GROUNDING RULES:\n\
         - Ground EVERY title, description, chapter, tag, Shorts title/description, and caption ONLY in real topics, arguments, examples, and facts spoken in the transcript above. NEVER invent stats, claims, or topics.\n\
         - ANTI-SPOILER TITLE RULE: Never spoil or give away the final twist/debunk/conclusion right in the title (avoid flat summaries like 'X Bukan Y'). Build an authentic curiosity gap, contrast, mystery, or stakes that makes the viewer want to click and watch.\n\
         - FORBIDDEN AI SLOP PHRASES: \"Pembahasan Lengkap\", \"Bedah Tuntas\", \"Di era digital\", \"Mari kita selami\", \"Rahasia di balik\", \"Kunci sukses\", \"Simak sampai habis\", \"Bagian mana yang paling relevan\", \"Everything You Need to Know\", \"Full Breakdown\", \"In today's fast-paced world\", \"Let's dive in\", \"Unlock\", \"Elevate\", \"Game-changer\", \"Delve\".\n\
         - Keep hooks sharp, concrete, and conversational; avoid filler fluff, excessive emojis, and em dashes.\n\n\
         {chapters_instruction}\n\n\
         Return ONLY valid JSON with keys:\n\
         - primary_title (string, 42-64 chars, strong curiosity hook + main topic/search keyword grounded in transcript, no ending spoiler)\n\
         - alt_titles (array of 3 genuinely different CTR angles: e.g. curiosity question, contrast/paradox hook, and specific fact/number hook, each keeping the core topic discoverable)\n\
         - chapters (optional array of {{\"start_sec\": number, \"title\": string}} starting at 0)\n\
         - {desc_spec}\n\
         - youtube_tags (array of 15-22 high-intent search tags mixing broad core topic terms, specific entities/events from transcript, and multi-word long-tail search queries, total 380-480 chars)\n\
         - shorts_title (string <= 75 chars, punchy vertical hook distinct from primary_title)\n\
         - shorts_description (string, 1-3 direct sentences + #Shorts + 3 niche hashtags)\n\
         - instagram_caption (string <= 1400 chars, value takeaway + natural question + 4-5 hashtags)\n\
         - tiktok_caption (string <= 280 chars, direct hook + 4 hashtags)\n\
         - facebook_caption (string, brief insight + grounded discussion prompt)\n\
         - threads_post (string <= 480 chars, human conversational insight + 1 specific question, no em dash)",
        total_dur,
    );

    (prompt, total_dur, can_refine_chapters)
}

/// Optional LLM packaging enhancer (Gemini / OpenAI / OpenAI-Compatible / Anthropic).
pub async fn enhance_seo_with_llm(
    project: &ProjectImport,
    base: &SeoPackage,
    cfg: &AppConfig,
) -> Result<SeoPackage> {
    let is_en = resolve_content_is_english(cfg);
    let (prompt, total_dur, can_refine_chapters) = build_seo_enhance_prompt(project, base, cfg);

    let raw_text = call_configured_llm(cfg, &prompt, true).await?;
    let cleaned = extract_json_object(&raw_text);
    let parsed: serde_json::Value = serde_json::from_str(cleaned)?;

    let sanitize = |s: &str| s.trim().replace(" \u{2014} ", ", ").replace('\u{2014}', ", ");

    let mut out = base.clone();
    let mut final_chapters = project.chapters.clone();
    if can_refine_chapters {
        let mut parsed_chaps = parsed["chapters"]
            .as_array()
            .map(|arr| sanitize_chapters(arr, total_dur))
            .unwrap_or_default();
        if parsed_chaps.len() >= 2 {
            populate_chapter_excerpts(&mut parsed_chaps, &base.srt_subtitles);
            final_chapters = parsed_chaps;
        } else if final_chapters.len() <= 1 {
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
        let clean_t = sanitize(t);
        if !clean_t.is_empty() {
            out.primary_title = if clean_t.chars().count() > 100 {
                truncate_on_word_boundary(&clean_t, 100)
            } else {
                clean_t
            };
        }
    }
    let mut titles = vec![out.primary_title.clone()];
    if let Some(arr) = parsed["alt_titles"].as_array() {
        for v in arr {
            if let Some(s) = v.as_str() {
                let raw_c = sanitize(s);
                let clean = if raw_c.chars().count() > 100 {
                    truncate_on_word_boundary(&raw_c, 100)
                } else {
                    raw_c
                };
                if !clean.is_empty() && !titles.iter().any(|x| x == &clean) {
                    titles.push(clean);
                }
            }
        }
    }
    let title_lang = if is_en { "en" } else { "id" };
    out.title_variants = titles
        .iter()
        .map(|t| score_title_localized(t, title_lang))
        .collect();
    out.title_variants.sort_by_key(|t| std::cmp::Reverse(t.score));

    if let Some(d) = parsed["youtube_description"].as_str() {
        let mut desc = sanitize(d);
        if final_chapters.len() >= 2 && !desc.contains("00:00") && !desc.contains("0:00") {
            let header = if is_en { "Chapters:" } else { "Daftar Bab:" };
            desc.push_str(&format!("\n\n{header}\n{}", build_chapters_block(&final_chapters)));
        }
        let footer = cfg.brand_youtube_footer.trim();
        if !footer.is_empty() && !desc.contains(footer) {
            desc.push_str("\n\n");
            desc.push_str(footer);
        }
        out.youtube_description = if desc.chars().count() > 5000 {
            truncate_on_word_boundary(&desc, 5000)
        } else {
            desc
        };
    }
    if let Some(arr) = parsed["youtube_tags"].as_array() {
        let mut tags: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| sanitize(s).trim_start_matches('#').trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        for raw_tag in cfg.brand_default_tags.split(',') {
            let tag = sanitize(raw_tag).trim_start_matches('#').trim().to_string();
            if !tag.is_empty() {
                tags.push(tag);
            }
        }
        if !tags.is_empty() {
            out.youtube_tags = trim_youtube_tags(tags);
            out.youtube_tags_char_count = youtube_tags_char_count(&out.youtube_tags);
        }
    }
    if let Some(st) = parsed["shorts_title"].as_str() {
        let clean = sanitize(st);
        if !clean.is_empty() {
            out.shorts_title = Some(if clean.chars().count() > 90 {
                truncate_on_word_boundary(&clean, 90)
            } else {
                clean
            });
        }
    }
    if let Some(sd) = parsed["shorts_description"].as_str() {
        let clean = sanitize(sd);
        if !clean.is_empty() {
            out.shorts_description = Some(if clean.chars().count() > 5000 {
                truncate_on_word_boundary(&clean, 5000)
            } else {
                clean
            });
        }
    }
    if let Some(c) = parsed["instagram_caption"].as_str() {
        let clean = sanitize(c);
        if !clean.is_empty() {
            out.instagram_caption = if clean.chars().count() > 2200 {
                truncate_on_word_boundary(&clean, 2200)
            } else {
                clean
            };
        }
    }
    if let Some(c) = parsed["tiktok_caption"].as_str() {
        let clean = sanitize(c);
        if !clean.is_empty() {
            out.tiktok_caption = if clean.chars().count() > 2000 {
                truncate_on_word_boundary(&clean, 2000)
            } else {
                clean
            };
        }
    }
    if let Some(c) = parsed["facebook_caption"].as_str() {
        let clean = sanitize(c);
        if !clean.is_empty() {
            out.facebook_caption = if clean.chars().count() > 5000 {
                truncate_on_word_boundary(&clean, 5000)
            } else {
                clean
            };
        }
    }
    if let Some(c) = parsed["threads_post"].as_str() {
        let clean = sanitize(c);
        if !clean.is_empty() {
            out.threads_post = if clean.chars().count() > 495 {
                truncate_on_word_boundary(&clean, 495)
            } else {
                clean
            };
        }
    }

    Ok(out)
}
