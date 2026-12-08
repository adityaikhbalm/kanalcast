use super::ai_analysis::resolve_content_is_english;
use super::llm::{call_configured_llm, extract_json_object};
use super::packaging::{format_youtube_timestamp, truncate_on_word_boundary};
use crate::captions::parse_srt;
use crate::config::AppConfig;
use crate::error::Result;
use crate::models::{
    AudioPeak, ExcludedMontageHint, ExcludedRange, MontagePlan, MontageSegment, ProjectImport,
    WordTimestamp,
};
use std::collections::BTreeSet;

/// Complete grammatical or acoustically separated utterance block used for Highlight Montage selection.
#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptUtterance {
    pub id: usize,
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
    pub ends_sentence: bool,
}

fn round_centi(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

fn trim_closing_wrappers(token: &str) -> &str {
    token.trim().trim_end_matches(['"', '\'', ')', ']', '}', '»'])
}

fn ends_with_sentence_punct(token: &str) -> bool {
    let core = trim_closing_wrappers(token);
    if core.is_empty() || core.ends_with("..") {
        return false;
    }
    if core.ends_with('?') || core.ends_with('!') {
        return true;
    }
    if !core.ends_with('.') {
        return false;
    }
    let lower = core.to_ascii_lowercase();
    const ABBREVIATIONS: &[&str] = &[
        "dr.", "mr.", "mrs.", "ms.", "prof.", "no.", "rp.", "vs.", "etc.", "dst.", "dll.", "tgl.",
        "hr.", "hlm.", "st.", "jr.", "sr.", "inc.", "ltd.", "pt.", "cv.",
    ];
    if ABBREVIATIONS.contains(&lower.as_str()) {
        return false;
    }
    let before_dot = &lower[..lower.len() - 1];
    // Avoid treating single-letter initials ("A.") as sentence ends.
    !(before_dot.len() == 1 && before_dot.chars().all(|c| c.is_ascii_alphabetic()))
}

fn ends_with_clause_punct(token: &str) -> bool {
    let core = trim_closing_wrappers(token);
    core.ends_with([',', ';', ':'])
}

fn is_dangling_connector(text: &str) -> bool {
    let Some(first) = text.split_whitespace().next() else {
        return false;
    };
    let clean: String = first
        .trim_matches(|c: char| !c.is_alphabetic())
        .to_ascii_lowercase();
    matches!(
        clean.as_str(),
        "dan"
            | "tapi"
            | "tetapi"
            | "atau"
            | "karena"
            | "sebab"
            | "sehingga"
            | "yang"
            | "lalu"
            | "kemudian"
            | "and"
            | "but"
            | "or"
            | "because"
            | "so"
            | "then"
    )
}

fn words_to_utterances(words: &[WordTimestamp], total_dur: f64) -> Vec<TranscriptUtterance> {
    let max_d = total_dur.max(0.5);
    let mut clean: Vec<WordTimestamp> = words
        .iter()
        .filter_map(|w| {
            let trimmed = w.word.trim();
            if trimmed.is_empty() || !w.start_sec.is_finite() || !w.end_sec.is_finite() {
                return None;
            }
            let s = w.start_sec.clamp(0.0, max_d);
            let e = w.end_sec.clamp(s + 0.02, max_d.max(s + 0.02));
            Some(WordTimestamp {
                word: trimmed.to_string(),
                start_sec: s,
                end_sec: e,
            })
        })
        .collect();
    if clean.is_empty() {
        return Vec::new();
    }
    clean.sort_by(|a, b| {
        a.start_sec
            .partial_cmp(&b.start_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut utterances = Vec::new();
    let mut chunk_start = 0usize;
    let mut idx = 0usize;
    while idx < clean.len() {
        let is_last = idx + 1 == clean.len();
        let next_gap = if !is_last {
            (clean[idx + 1].start_sec - clean[idx].end_sec).max(0.0)
        } else {
            f64::INFINITY
        };
        let cur_words = idx - chunk_start + 1;
        let cur_dur = clean[idx].end_sec - clean[chunk_start].start_sec;
        let last_tok = &clean[idx].word;
        let is_sentence = ends_with_sentence_punct(last_tok);
        let is_clause = ends_with_clause_punct(last_tok);

        let split_at = if is_last || is_sentence || next_gap >= 0.42 {
            Some((idx, is_sentence || next_gap >= 0.42))
        } else if (cur_words >= 16 || cur_dur >= 7.5) && (is_clause || next_gap >= 0.22) {
            Some((idx, false))
        } else if cur_words >= 32 || cur_dur >= 13.5 {
            // Hard cap: split on widest trailing gap or clause punctuation instead of blindly slicing.
            let half = chunk_start + (cur_words / 2).max(1);
            let mut best_j = idx;
            let mut best_score = -1.0_f64;
            for j in half..idx {
                let g = (clean[j + 1].start_sec - clean[j].end_sec).max(0.0);
                let punct_bonus = if ends_with_clause_punct(&clean[j].word) {
                    0.5
                } else {
                    0.0
                };
                if g + punct_bonus > best_score {
                    best_score = g + punct_bonus;
                    best_j = j;
                }
            }
            Some((best_j, ends_with_sentence_punct(&clean[best_j].word)))
        } else {
            None
        };

        if let Some((end_j, ended_cleanly)) = split_at {
            let text = clean[chunk_start..=end_j]
                .iter()
                .map(|w| w.word.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            utterances.push(TranscriptUtterance {
                id: utterances.len() + 1,
                start_sec: round_centi(clean[chunk_start].start_sec),
                end_sec: round_centi(clean[end_j].end_sec),
                text,
                ends_sentence: ended_cleanly,
            });
            chunk_start = end_j + 1;
            idx = chunk_start;
        } else {
            idx += 1;
        }
    }

    utterances
}

fn srt_to_utterances(srt_content: &str, total_dur: f64) -> Vec<TranscriptUtterance> {
    let max_d = total_dur.max(0.5);
    let cues = parse_srt(srt_content);
    if cues.is_empty() {
        return Vec::new();
    }

    let mut merged: Vec<(f64, f64, String)> = Vec::new();
    for cue in cues {
        let s = cue.start_sec.clamp(0.0, max_d);
        let e = cue.end_sec.clamp(s + 0.05, max_d.max(s + 0.05));
        let clean = cue.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if clean.is_empty() {
            continue;
        }
        if let Some((prev_s, prev_e, prev_text)) = merged.last_mut() {
            let prev_complete = ends_with_sentence_punct(prev_text);
            let gap = s - *prev_e;
            let combined_words =
                prev_text.split_whitespace().count() + clean.split_whitespace().count();
            if !prev_complete && gap < 0.48 && (e - *prev_s) <= 12.0 && combined_words <= 32 {
                prev_text.push(' ');
                prev_text.push_str(&clean);
                *prev_e = e.max(*prev_e);
                continue;
            }
        }
        merged.push((s, e, clean));
    }

    merged
        .into_iter()
        .enumerate()
        .map(|(i, (s, e, text))| {
            let ends_sentence = ends_with_sentence_punct(&text);
            TranscriptUtterance {
                id: i + 1,
                start_sec: round_centi(s),
                end_sec: round_centi(e),
                text,
                ends_sentence,
            }
        })
        .collect()
}

/// Builds indexed complete utterances from Whisper word timestamps (preferred) or `.SRT` cues.
pub fn build_utterances_from_transcript(
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    total_dur: f64,
) -> Vec<TranscriptUtterance> {
    if let Some(w) = words {
        let valid_count = w
            .iter()
            .filter(|x| {
                x.start_sec.is_finite()
                    && x.end_sec.is_finite()
                    && x.end_sec > x.start_sec
                    && !x.word.trim().is_empty()
            })
            .count();
        if valid_count >= 2 {
            let from_words = words_to_utterances(w, total_dur);
            if !from_words.is_empty() {
                return from_words;
            }
        }
    }
    srt_to_utterances(srt_content, total_dur)
}

fn format_utterance_line(u: &TranscriptUtterance) -> String {
    format!("u{} [{:.1}-{:.1}s] {}", u.id, u.start_sec, u.end_sec, u.text)
}

/// Formats indexed utterances for LLM prompts using contiguous multi-sentence windows when over budget.
pub fn format_utterances_for_llm(
    utterances: &[TranscriptUtterance],
    audio_peaks: &[AudioPeak],
    max_chars: usize,
) -> String {
    if utterances.is_empty() || max_chars == 0 {
        return String::new();
    }

    let lines: Vec<String> = utterances.iter().map(format_utterance_line).collect();
    let total_chars: usize = lines.iter().map(|l| l.len()).sum::<usize>() + lines.len().saturating_sub(1);
    if total_chars <= max_chars {
        return lines.join("\n");
    }

    let n = utterances.len();
    let mut windows: Vec<(usize, usize)> = Vec::new();
    let push_window = |list: &mut Vec<(usize, usize)>, center: usize| {
        let s = center.saturating_sub(2);
        let e = (center + 2).min(n - 1);
        list.push((s, e));
    };

    windows.push((0, 4.min(n - 1)));
    windows.push((n.saturating_sub(5), n - 1));

    for pk in audio_peaks.iter().take(6) {
        if let Some((idx, _)) = utterances.iter().enumerate().min_by(|(_, a), (_, b)| {
            let da = ((a.start_sec + a.end_sec) * 0.5 - pk.time_sec).abs();
            let db = ((b.start_sec + b.end_sec) * 0.5 - pk.time_sec).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        }) {
            push_window(&mut windows, idx);
        }
    }

    if n > 10 {
        for slot in 1..6 {
            let center = (slot * n) / 6;
            push_window(&mut windows, center.min(n - 1));
        }
    }

    windows.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in windows {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 + 2 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }

    let mut selected_indices = BTreeSet::new();
    let marker = "... (skipped) ...";
    // Always preserve opening and closing windows first, then add remaining windows within budget.
    let mut used_chars = 0usize;
    let mut ordered_windows: Vec<(usize, usize)> = Vec::new();
    if let Some(&first) = merged.first() {
        ordered_windows.push(first);
    }
    if merged.len() >= 2 {
        if let Some(&last) = merged.last() {
            ordered_windows.push(last);
        }
    }
    for &w in merged.iter().skip(1).take(merged.len().saturating_sub(2)) {
        ordered_windows.push(w);
    }

    for (ws, we) in ordered_windows {
        for (idx, line) in lines.iter().enumerate().take(we + 1).skip(ws) {
            let line_cost = line.len() + marker.len() + 2;
            if used_chars + line_cost > max_chars && !selected_indices.is_empty() {
                break;
            }
            if selected_indices.insert(idx) {
                used_chars += line.len() + 1;
            }
        }
    }

    let mut out = String::new();
    let mut prev_idx: Option<usize> = None;
    for idx in selected_indices {
        if let Some(p) = prev_idx {
            if idx > p + 1 && out.len() + marker.len() + lines[idx].len() + 2 <= max_chars {
                out.push('\n');
                out.push_str(marker);
            }
        }
        if !out.is_empty() {
            if out.chars().count() + lines[idx].chars().count() + 1 > max_chars {
                break;
            }
            out.push('\n');
        }
        out.push_str(&lines[idx]);
        prev_idx = Some(idx);
    }
    out
}

fn segments_overlap_heavily(existing: &[MontageSegment], cand_s: f64, cand_e: f64) -> bool {
    let cand_dur = (cand_e - cand_s).max(0.1);
    existing.iter().any(|seg| {
        let ov_s = seg.start_sec.max(cand_s);
        let ov_e = seg.end_sec.min(cand_e);
        if ov_e <= ov_s {
            return false;
        }
        let ov = ov_e - ov_s;
        let min_d = (seg.end_sec - seg.start_sec).min(cand_dur).max(0.1);
        ov / min_d > 0.65
    })
}

/// Sanitizes Highlight Montage segments within `[0..total_dur]` at 0.01s precision,
/// dropping micro-clips and heavily overlapping duplicate segments.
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
        let s = round_centi(seg.start_sec.clamp(0.0, (max_d - 2.5).max(0.0)));
        let e = round_centi(seg.end_sec.clamp(s + 2.5, max_d));
        let dur = e - s;
        if dur < 2.4 || segments_overlap_heavily(&out, s, e) {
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

/// Adjusts an utterance range `[start_idx..=end_idx]` using adjacent acoustic silence spans
/// and breath padding (`~100ms` lead-in, `~150ms` decay), strictly avoiding neighboring speech.
pub(super) fn refine_segment_with_pauses(
    utterances: &[TranscriptUtterance],
    start_idx: usize,
    end_idx: usize,
    silence_spans: &[(f64, f64)],
    total_dur: f64,
) -> (f64, f64) {
    let raw_start = utterances[start_idx].start_sec;
    let raw_end = utterances[end_idx].end_sec;

    let lead_idx = silence_spans.partition_point(|&(_, se)| se < raw_start - 0.30);
    let lead_sil = silence_spans[lead_idx..]
        .iter()
        .copied()
        .take_while(|&(ss, _)| ss <= raw_start + 0.08)
        .filter(|&(ss, se)| se >= raw_start - 0.30 && se >= ss)
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut refined_start = match lead_sil {
        Some((ss, se)) => (se - 0.10).max(ss + 0.02),
        None => raw_start - 0.10,
    };
    refined_start = refined_start.max(0.0);
    if start_idx > 0 {
        let prev_end = utterances[start_idx - 1].end_sec;
        refined_start = refined_start.max((prev_end + 0.03).min(raw_start));
    }

    let tail_idx = silence_spans.partition_point(|&(ss, _)| ss < raw_end - 0.08);
    let tail_sil = silence_spans[tail_idx..]
        .iter()
        .copied()
        .take_while(|&(ss, _)| ss <= raw_end + 0.35)
        .filter(|&(ss, se)| se >= ss)
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut refined_end = match tail_sil {
        Some((ss, se)) => (ss + 0.14).min(se - 0.02),
        None => raw_end + 0.15,
    };
    refined_end = refined_end.min(total_dur.max(raw_end));
    if end_idx + 1 < utterances.len() {
        let next_start = utterances[end_idx + 1].start_sec;
        refined_end = refined_end.min((next_start - 0.03).max(raw_end));
    }

    if refined_end <= refined_start + 0.1 {
        (round_centi(raw_start), round_centi(raw_end))
    } else {
        (round_centi(refined_start), round_centi(refined_end))
    }
}

pub(super) fn parse_utterance_id_val(val: &serde_json::Value) -> Option<usize> {
    if let Some(n) = val.as_u64() {
        return usize::try_from(n).ok().filter(|&x| x >= 1);
    }
    let s = val.as_str()?.trim();
    let stripped = s
        .strip_prefix('u')
        .or_else(|| s.strip_prefix('U'))
        .unwrap_or(s)
        .trim();
    stripped.parse::<usize>().ok().filter(|&x| x >= 1)
}

pub(super) fn snap_sec_range_to_utterances(
    utterances: &[TranscriptUtterance],
    s: f64,
    e: f64,
) -> Option<(usize, usize)> {
    if utterances.is_empty() || !s.is_finite() || !e.is_finite() || e <= s {
        return None;
    }
    let overlapping: Vec<usize> = utterances
        .iter()
        .enumerate()
        .filter(|(_, u)| u.end_sec > s + 0.15 && u.start_sec < e - 0.15)
        .map(|(i, _)| i)
        .collect();
    if let (Some(&first), Some(&last)) = (overlapping.first(), overlapping.last()) {
        return Some((first, last));
    }
    let center = (s + e) * 0.5;
    let nearest = utterances
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let da = ((a.start_sec + a.end_sec) * 0.5 - center).abs();
            let db = ((b.start_sec + b.end_sec) * 0.5 - center).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)?;
    Some((nearest, nearest))
}

pub(super) fn complete_utterance_boundaries(
    utterances: &[TranscriptUtterance],
    mut start_idx: usize,
    mut end_idx: usize,
) -> (usize, usize) {
    if utterances.is_empty() {
        return (0, 0);
    }
    if end_idx < start_idx {
        std::mem::swap(&mut start_idx, &mut end_idx);
    }
    let last_idx = utterances.len() - 1;
    start_idx = start_idx.min(last_idx);
    end_idx = end_idx.min(last_idx);

    // Prevent ending mid-sentence when the next utterance directly continues it.
    let mut steps = 0usize;
    while steps < 2
        && end_idx < last_idx
        && !utterances[end_idx].ends_sentence
        && (utterances[end_idx + 1].start_sec - utterances[end_idx].end_sec) < 0.45
    {
        let next_dur = utterances[end_idx + 1].end_sec - utterances[start_idx].start_sec;
        if next_dur > 18.0 {
            break;
        }
        end_idx += 1;
        steps += 1;
    }

    // Avoid starting directly on a dangling connector linked tightly to the prior incomplete clause.
    if start_idx > 0
        && !utterances[start_idx - 1].ends_sentence
        && (utterances[start_idx].start_sec - utterances[start_idx - 1].end_sec) < 0.35
        && is_dangling_connector(&utterances[start_idx].text)
    {
        let pulled_dur = utterances[end_idx].end_sec - utterances[start_idx - 1].start_sec;
        if pulled_dur <= 18.0 {
            start_idx -= 1;
        } else if end_idx > start_idx
            && (utterances[end_idx].end_sec - utterances[start_idx + 1].start_sec) >= 3.0
        {
            start_idx += 1;
        }
    }

    (start_idx, end_idx)
}

fn summarize_utterance_span(utterances: &[TranscriptUtterance], s_idx: usize, e_idx: usize) -> String {
    let joined = utterances[s_idx..=e_idx]
        .iter()
        .map(|u| u.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    joined.chars().take(72).collect()
}

pub(crate) fn resolve_llm_montages_json(
    val: &serde_json::Value,
    utterances: &[TranscriptUtterance],
    silence_spans: &[(f64, f64)],
    total_dur: f64,
) -> Vec<MontagePlan> {
    let Some(arr) = val["montages"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (m_idx, item) in arr.iter().enumerate().take(4) {
        let Some(segs_arr) = item["segments"].as_array() else {
            continue;
        };
        let mut raw_segs = Vec::new();
        for seg in segs_arr {
            let resolved_bounds = if !utterances.is_empty() {
                let by_id = parse_utterance_id_val(&seg["start_id"]).map(|sid| {
                    let eid = parse_utterance_id_val(&seg["end_id"]).unwrap_or(sid);
                    (sid.saturating_sub(1), eid.saturating_sub(1))
                });
                let by_span = by_id.or_else(|| {
                    let s = seg["start_sec"].as_f64()?;
                    let e = seg["end_sec"].as_f64()?;
                    snap_sec_range_to_utterances(utterances, s, e)
                });
                by_span.map(|(si, ei)| {
                    let (csi, cei) = complete_utterance_boundaries(utterances, si, ei);
                    refine_segment_with_pauses(utterances, csi, cei, silence_spans, total_dur)
                })
            } else {
                let s = seg["start_sec"].as_f64().unwrap_or(-1.0);
                let e = seg["end_sec"].as_f64().unwrap_or(-1.0);
                if s >= 0.0 && e > s + 2.0 {
                    Some((s, e))
                } else {
                    None
                }
            };

            let Some((s, e)) = resolved_bounds else {
                continue;
            };
            if e > s + 1.8 {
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
    out
}

fn expand_utterance_window(
    utterances: &[TranscriptUtterance],
    anchor_idx: usize,
    target_min_sec: f64,
    target_max_sec: f64,
) -> (usize, usize) {
    let n = utterances.len();
    let mut start_idx = anchor_idx.min(n - 1);
    let mut end_idx = start_idx;

    while end_idx + 1 < n {
        let cur_dur = utterances[end_idx].end_sec - utterances[start_idx].start_sec;
        let next_dur = utterances[end_idx + 1].end_sec - utterances[start_idx].start_sec;
        let should_complete = !utterances[end_idx].ends_sentence && next_dur <= target_max_sec + 2.5;
        if (cur_dur < target_min_sec && next_dur <= target_max_sec) || should_complete {
            end_idx += 1;
        } else {
            break;
        }
    }

    if start_idx > 0
        && utterances[end_idx].end_sec - utterances[start_idx].start_sec < 3.0
        && utterances[end_idx].end_sec - utterances[start_idx - 1].start_sec <= target_max_sec
    {
        start_idx -= 1;
    }

    complete_utterance_boundaries(utterances, start_idx, end_idx)
}

/// Returns `true` when two segments overlap heavily or start almost identically.
pub(crate) fn segment_overlaps_excluded_range(s: f64, e: f64, ex: &ExcludedRange) -> bool {
    if !s.is_finite() || !e.is_finite() || !ex.start_sec.is_finite() || !ex.end_sec.is_finite() {
        return false;
    }
    let ov_s = s.max(ex.start_sec);
    let ov_e = e.min(ex.end_sec);
    if ov_e <= ov_s {
        return false;
    }
    let ov = ov_e - ov_s;
    let min_len = (e - s).min(ex.end_sec - ex.start_sec).max(0.1);
    ov / min_len >= 0.40 || (s - ex.start_sec).abs() < 4.0
}

/// Checks whether a MontagePlan repeats an excluded montage title or substantially overlaps its scenes.
pub(crate) fn montage_plan_overlaps_excluded(
    plan: &MontagePlan,
    excluded: &[ExcludedMontageHint],
) -> bool {
    if excluded.is_empty() {
        return false;
    }
    let plan_dur: f64 = plan
        .segments
        .iter()
        .map(|seg| (seg.end_sec - seg.start_sec).max(0.0))
        .sum();
    let plan_label = plan.label.trim().to_ascii_lowercase();

    for ex in excluded {
        let ex_label = ex.label.trim().to_ascii_lowercase();
        if !ex_label.is_empty() && !plan_label.is_empty() && ex_label == plan_label {
            return true;
        }
        if ex.segments.is_empty() || plan.segments.is_empty() {
            continue;
        }
        let mut overlapped_sec = 0.0_f64;
        let mut matched_segs = 0usize;
        for seg in &plan.segments {
            let seg_dur = (seg.end_sec - seg.start_sec).max(0.0);
            let mut seg_ov = 0.0_f64;
            let mut matched = false;
            for r in &ex.segments {
                let ov = (seg.end_sec.min(r.end_sec) - seg.start_sec.max(r.start_sec)).max(0.0);
                seg_ov += ov;
                if segment_overlaps_excluded_range(seg.start_sec, seg.end_sec, r) {
                    matched = true;
                }
            }
            overlapped_sec += seg_ov.min(seg_dur);
            if matched {
                matched_segs += 1;
            }
        }
        if (plan_dur > 0.0 && overlapped_sec / plan_dur >= 0.45)
            || matched_segs * 2 >= plan.segments.len()
        {
            return true;
        }
    }
    false
}

fn montage_plan_to_hint(plan: &MontagePlan) -> ExcludedMontageHint {
    ExcludedMontageHint {
        label: plan.label.clone(),
        segments: plan
            .segments
            .iter()
            .map(|s| ExcludedRange {
                start_sec: s.start_sec,
                end_sec: s.end_sec,
                label: Some(s.role.clone()),
            })
            .collect(),
    }
}

/// Deterministic offline Highlight Montage builder aligned to complete utterance boundaries
/// and refined with optional acoustic pauses.
pub fn suggest_montages_offline_detailed(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
) -> Vec<MontagePlan> {
    suggest_montages_offline_with_exclusions(
        project,
        srt_content,
        words,
        audio_peaks,
        silence_spans,
        &[],
    )
}

const VARIATION_HOOK_TERMS: &[&str] = &[
    "?", "ternyata", "rahasia", "kenapa", "mengapa", "bahaya", "fakta", "jangan",
    "kesalahan", "caranya", "tips", "penting", "why", "secret", "mistake", "never",
    "actually", "truth", "how to",
];

fn unique_montage_label(base: &str, suffix: &str, excluded: &[ExcludedMontageHint]) -> String {
    let base_conflict = excluded
        .iter()
        .any(|ex| ex.label.trim().eq_ignore_ascii_case(base));
    if !base_conflict {
        return base.to_string();
    }
    let mut n = excluded.len() + 1;
    loop {
        let candidate = format!("Variasi Montage #{n}: {suffix}");
        if !excluded
            .iter()
            .any(|ex| ex.label.trim().eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
        n += 1;
    }
}

struct VariationTemplate<'a> {
    id: &'a str,
    base_label: &'a str,
    label_suffix: &'a str,
    reason: &'a str,
    score: u8,
    transition: &'a str,
    roles: &'a [&'a str],
}

fn pick_fresh_variation_plan(
    tmpl: &VariationTemplate<'_>,
    candidates: &[(f64, f64, u16, String)],
    excluded_segs: &[ExcludedRange],
    acc_excluded: &[ExcludedMontageHint],
    total_dur: f64,
) -> Option<MontagePlan> {
    let mut chosen: Vec<(f64, f64, String)> = Vec::new();
    for (s, e, _, summary) in candidates {
        if excluded_segs
            .iter()
            .any(|r| segment_overlaps_excluded_range(*s, *e, r))
        {
            continue;
        }
        let overlaps_chosen = chosen
            .iter()
            .any(|(cs, ce, _)| *s < *ce + 1.5 && *e + 1.5 > *cs);
        if overlaps_chosen {
            continue;
        }
        chosen.push((*s, *e, summary.clone()));
        if chosen.len() >= 4 {
            break;
        }
    }
    if chosen.len() < 2 {
        return None;
    }
    chosen.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let raw_segs: Vec<MontageSegment> = chosen
        .into_iter()
        .enumerate()
        .map(|(idx, (s, e, note))| MontageSegment {
            start_sec: s,
            end_sec: e,
            role: tmpl
                .roles
                .get(idx)
                .copied()
                .unwrap_or("Scene")
                .to_string(),
            note,
        })
        .collect();
    let clean = sanitize_montage_segments(&raw_segs, total_dur);
    if clean.len() < 2 {
        return None;
    }
    let plan = MontagePlan {
        id: tmpl.id.to_string(),
        label: unique_montage_label(tmpl.base_label, tmpl.label_suffix, acc_excluded),
        reason: tmpl.reason.to_string(),
        score: Some(tmpl.score),
        transition: tmpl.transition.to_string(),
        segments: clean,
    };
    if montage_plan_overlaps_excluded(&plan, acc_excluded) {
        None
    } else {
        Some(plan)
    }
}

/// Variation-aware deterministic offline Highlight Montage builder that avoids previously
/// generated or dismissed montage plans and segment ranges.
pub fn suggest_montages_offline_with_exclusions(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
    excluded_montages: &[ExcludedMontageHint],
) -> Vec<MontagePlan> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(12.0);
    let utterances = build_utterances_from_transcript(srt_content, words, total_dur);

    if !excluded_montages.is_empty() && utterances.len() >= 2 {
        let mut excluded_segs: Vec<ExcludedRange> = excluded_montages
            .iter()
            .flat_map(|m| m.segments.iter().cloned())
            .filter(|r| r.start_sec.is_finite() && r.end_sec.is_finite() && r.end_sec > r.start_sec)
            .collect();
        let mut acc_excluded = excluded_montages.to_vec();

        let mut candidates: Vec<(f64, f64, u16, String)> = Vec::new();
        for anchor in 0..utterances.len() {
            let (s_idx, e_idx) = expand_utterance_window(&utterances, anchor, 6.0, 13.0);
            let (s, e) =
                refine_segment_with_pauses(&utterances, s_idx, e_idx, silence_spans, total_dur);
            if e - s < 2.5 {
                continue;
            }
            if excluded_segs
                .iter()
                .any(|r| segment_overlaps_excluded_range(s, e, r))
            {
                continue;
            }
            let combined = utterances[s_idx..=e_idx]
                .iter()
                .map(|u| u.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let lower = combined.to_ascii_lowercase();
            let hook_hits = VARIATION_HOOK_TERMS
                .iter()
                .filter(|t| lower.contains(**t))
                .count() as u16;
            let word_density = ((combined.split_whitespace().count() as f64 / (e - s).max(1.0))
                * 5.0)
                .round()
                .clamp(0.0, 20.0) as u16;
            let peak_bonus = if audio_peaks
                .iter()
                .any(|pk| pk.time_sec >= s - 1.5 && pk.time_sec <= e + 1.5)
            {
                15
            } else {
                0
            };
            let score = 50 + hook_hits * 8 + word_density + peak_bonus;
            candidates.push((
                s,
                e,
                score,
                summarize_utterance_span(&utterances, s_idx, e_idx),
            ));
        }
        candidates.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        });

        let mut plans = Vec::new();
        let story_tmpl = VariationTemplate {
            id: "montage-var-story",
            base_label: "Variasi Montage: Alur Alternatif",
            label_suffix: "Alur Alternatif",
            reason: "Merangkai momen lain yang belum dipakai ke alur Hook hingga Klimaks.",
            score: 87,
            transition: "cut",
            roles: &["Hook", "Poin Inti", "Fakta Kunci", "Klimaks"],
        };
        if let Some(plan1) = pick_fresh_variation_plan(
            &story_tmpl,
            &candidates,
            &excluded_segs,
            &acc_excluded,
            total_dur,
        ) {
            for seg in &plan1.segments {
                excluded_segs.push(ExcludedRange {
                    start_sec: seg.start_sec,
                    end_sec: seg.end_sec,
                    label: Some(seg.role.clone()),
                });
            }
            acc_excluded.push(montage_plan_to_hint(&plan1));
            plans.push(plan1);
        }

        let highlights_tmpl = VariationTemplate {
            id: "montage-var-highlights",
            base_label: "Variasi Montage: Momen & Hook Lain",
            label_suffix: "Momen & Hook Lain",
            reason: "Kompilasi variasi adegan berbeda dengan transisi crossfade halus.",
            score: 84,
            transition: "crossfade",
            roles: &["Hook", "Highlight", "Fakta Kunci", "Penutup"],
        };
        if let Some(plan2) = pick_fresh_variation_plan(
            &highlights_tmpl,
            &candidates,
            &excluded_segs,
            &acc_excluded,
            total_dur,
        ) {
            plans.push(plan2);
        }
        return plans;
    }

    let mut plans = Vec::new();

    if utterances.len() >= 2 {
        let n = utterances.len();
        let picks = [0, n / 3, (n * 2) / 3, n.saturating_sub(2)];
        let roles = ["Hook", "Poin Inti", "Fakta Kunci", "Klimaks"];
        let mut story_segs = Vec::new();
        let mut prev_end = -1.0_f64;

        for (k, &anchor) in picks.iter().enumerate() {
            let (s_idx, e_idx) = expand_utterance_window(&utterances, anchor, 6.0, 12.0);
            let (s, e) =
                refine_segment_with_pauses(&utterances, s_idx, e_idx, silence_spans, total_dur);
            if s < prev_end + 1.0 || segments_overlap_heavily(&story_segs, s, e) || e - s < 2.5 {
                continue;
            }
            prev_end = e;
            story_segs.push(MontageSegment {
                start_sec: s,
                end_sec: e,
                role: roles[k].to_string(),
                note: summarize_utterance_span(&utterances, s_idx, e_idx),
            });
        }
        let clean_story = sanitize_montage_segments(&story_segs, total_dur);
        if clean_story.len() >= 2 {
            plans.push(MontagePlan {
                id: "montage-story".into(),
                label: "Montage 1: Hook, Inti & Klimaks".into(),
                reason: "Menggabungkan kalimat pembuka, poin inti, dan klimaks tanpa memotong ucapan.".into(),
                score: Some(89),
                transition: "cut".into(),
                segments: clean_story,
            });
        }

        if audio_peaks.len() >= 2 {
            let mut peak_segs = Vec::new();
            for (i, pk) in audio_peaks.iter().take(4).enumerate() {
                let target_t = (pk.time_sec - 2.5).max(0.0);
                let Some((anchor, _)) = utterances.iter().enumerate().min_by(|(_, a), (_, b)| {
                    (a.start_sec - target_t)
                        .abs()
                        .partial_cmp(&(b.start_sec - target_t).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                }) else {
                    continue;
                };
                let (s_idx, e_idx) = expand_utterance_window(&utterances, anchor, 6.0, 11.5);
                let (s, e) =
                    refine_segment_with_pauses(&utterances, s_idx, e_idx, silence_spans, total_dur);
                if segments_overlap_heavily(&peak_segs, s, e)
                    || peak_segs
                        .iter()
                        .any(|ex: &MontageSegment| (ex.start_sec - s).abs() < 4.0)
                    || e - s < 2.5
                {
                    continue;
                }
                peak_segs.push(MontageSegment {
                    start_sec: s,
                    end_sec: e,
                    role: if i == 0 {
                        "Hook Energi".into()
                    } else {
                        format!("Puncak #{}", i + 1)
                    },
                    note: format!(
                        "Energi vokal {:.1} dB ({}): {}",
                        pk.rms_db,
                        format_youtube_timestamp(pk.time_sec),
                        utterances[s_idx].text.chars().take(48).collect::<String>()
                    ),
                });
            }
            let clean_peaks = sanitize_montage_segments(&peak_segs, total_dur);
            if clean_peaks.len() >= 2 {
                plans.push(MontagePlan {
                    id: "montage-peaks".into(),
                    label: "Montage 2: Kompilasi Puncak Audio".into(),
                    reason: "Menjahit momen intonasi tertinggi tepat pada batas kalimat dan jeda napas.".into(),
                    score: Some(86),
                    transition: "crossfade".into(),
                    segments: clean_peaks,
                });
            }
        }
        if !plans.is_empty() {
            return plans;
        }
    }

    // Chapter or duration-based fallback when no transcript exists.
    let anchor_points: Vec<(f64, String, String)> = if project.chapters.len() >= 2 {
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
            (
                (total_dur * 0.35).min(total_dur - 4.0),
                "Inti".into(),
                "Bagian tengah".into(),
            ),
            (
                (total_dur * 0.72).min(total_dur - 4.0),
                "Klimaks".into(),
                "Poin utama".into(),
            ),
        ]
    };

    let mut story_segs = Vec::new();
    for (s, role, note) in anchor_points {
        let s_clamped = round_centi(s.clamp(0.0, (total_dur - 3.5).max(0.0)));
        let e_clamped = round_centi((s_clamped + 10.0).min(total_dur));
        if story_segs
            .iter()
            .any(|ex: &MontageSegment| (ex.start_sec - s_clamped).abs() < 4.0)
        {
            continue;
        }
        story_segs.push(MontageSegment {
            start_sec: s_clamped,
            end_sec: e_clamped,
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
    if !excluded_montages.is_empty() {
        plans.retain(|p| !montage_plan_overlaps_excluded(p, excluded_montages));
    }
    plans
}

/// Deterministic offline Highlight Montage builder selecting 3-5 varied moments (Hook -> Core -> Climax).
pub fn suggest_montages_offline(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
) -> Vec<MontagePlan> {
    suggest_montages_offline_detailed(project, srt_content, None, audio_peaks, &[])
}

/// Uses AI Utterance-ID selection + Whisper word & acoustic pause snapping to propose
/// 2-3 cohesive multi-scene Highlight Montages, falling back cleanly offline if unconfigured.
pub async fn detect_ai_highlight_montages_detailed(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
    cfg: &AppConfig,
) -> Result<Vec<MontagePlan>> {
    detect_ai_highlight_montages_with_exclusions(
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

/// Variation-aware AI Highlight Montage planner that avoids repeating previously generated or dismissed montages.
pub async fn detect_ai_highlight_montages_with_exclusions(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
    excluded_montages: &[ExcludedMontageHint],
    cfg: &AppConfig,
) -> Result<Vec<MontagePlan>> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(12.0);
    let utterances = build_utterances_from_transcript(srt_content, words, total_dur);
    let sampled_utterances = format_utterances_for_llm(&utterances, audio_peaks, 18_000);
    if sampled_utterances.trim().is_empty() && project.chapters.len() < 2 {
        return Ok(suggest_montages_offline_with_exclusions(
            project,
            srt_content,
            words,
            audio_peaks,
            silence_spans,
            excluded_montages,
        ));
    }

    let lang_hint = if resolve_content_is_english(cfg) {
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
    let avoid_hint = if excluded_montages.is_empty() {
        String::new()
    } else {
        let mut lines = Vec::new();
        for ex in excluded_montages.iter().take(8) {
            let segs = ex
                .segments
                .iter()
                .filter(|r| {
                    r.start_sec.is_finite() && r.end_sec.is_finite() && r.end_sec > r.start_sec
                })
                .map(|r| {
                    format!(
                        "{}-{}",
                        format_youtube_timestamp(r.start_sec),
                        format_youtube_timestamp(r.end_sec)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let lbl = if ex.label.trim().is_empty() {
                "Previous Montage".to_string()
            } else {
                truncate_on_word_boundary(ex.label.trim(), 48)
            };
            if segs.is_empty() {
                lines.push(format!("- {lbl}"));
            } else {
                lines.push(format!("- {lbl}: [{segs}]"));
            }
        }
        format!(
            "\nALREADY GENERATED OR DISMISSED MONTAGES (DO NOT REPEAT OR OVERLAP THESE):\n{}\nDesign FRESH Highlight Montage variations using DIFFERENT scenes, moments, and narrative angles.\n",
            lines.join("\n")
        )
    };
    let source_block = if !sampled_utterances.trim().is_empty() {
        format!(
            "Indexed spoken utterances (each `uN` is a complete spoken clause/sentence):\n{sampled_utterances}\n\n\
             Design 2 or 3 distinct Highlight Montage compilations.\n\
             Each montage MUST contain 3 to 5 non-overlapping scenes forming a cohesive story (Hook -> Core Point -> Climax -> Closing).\n\
             CRITICAL CUT RULES:\n\
             - NEVER invent raw timestamps. Select ONLY exact utterance IDs (`start_id`, `end_id`, integers like 14 or \"u14\") from the list above.\n\
             - Ensure every scene spans complete ideas (~4 to 16 seconds each, total ~25 to 58 seconds) and NEVER span across a `... (skipped) ...` gap.\n\
             Return STRICT JSON ONLY:\n\
             {{\"montages\": [{{\"label\": \"Short montage title\", \"reason\": \"Why this arc retains viewers\", \"score\": 94, \"transition\": \"cut\", \"segments\": [{{\"start_id\": \"u1\", \"end_id\": \"u3\", \"role\": \"Hook\", \"note\": \"Strong opening hook\"}}]}}]}}"
        )
    } else {
        let chaps = project
            .chapters
            .iter()
            .map(|c| format!("[{:.1}s-{:.1}s] {}", c.start_sec, c.end_sec, c.title))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "Chapter timeline context:\n{chaps}\n\n\
             Design 2 or 3 distinct Highlight Montage compilations stitching 3 to 5 non-contiguous scenes (4 to 16s each, total 25 to 58s within 0..{:.1}s).\n\
             Return STRICT JSON ONLY:\n\
             {{\"montages\": [{{\"label\": \"Short montage title\", \"reason\": \"Why this arc retains viewers\", \"score\": 94, \"transition\": \"cut\", \"segments\": [{{\"start_sec\": 0.0, \"end_sec\": 9.5, \"role\": \"Hook\", \"note\": \"Strong opening hook\"}}]}}]}}",
            total_dur
        )
    };

    let prompt = format!(
        "You are an expert short-form Highlight Montage editor (YouTube Shorts, TikTok, Reels).\n\
         Video title: {}\nTotal duration: {:.1}s.\n{lang_hint}{peaks_hint}{avoid_hint}\n{source_block}",
        project.name, total_dur
    );

    if let Ok(raw) = call_configured_llm(cfg, &prompt, true).await {
        let json_str = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
            let resolved = resolve_llm_montages_json(&val, &utterances, silence_spans, total_dur);
            let mut acc_excluded = excluded_montages.to_vec();
            let mut fresh = Vec::new();
            for mut plan in resolved {
                if montage_plan_overlaps_excluded(&plan, &acc_excluded) {
                    continue;
                }
                plan.id = if excluded_montages.is_empty() {
                    format!("ai-montage-{}", fresh.len() + 1)
                } else {
                    format!("ai-montage-var-{}", fresh.len() + 1)
                };
                acc_excluded.push(montage_plan_to_hint(&plan));
                fresh.push(plan);
            }
            if !fresh.is_empty() {
                return Ok(fresh);
            }
        }
    }

    Ok(suggest_montages_offline_with_exclusions(
        project,
        srt_content,
        words,
        audio_peaks,
        silence_spans,
        excluded_montages,
    ))
}

/// Backward-compatible AI Highlight Montage wrapper (SRT cues + audio peaks).
pub async fn detect_ai_highlight_montages(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
    cfg: &AppConfig,
) -> Result<Vec<MontagePlan>> {
    detect_ai_highlight_montages_detailed(project, srt_content, None, audio_peaks, &[], cfg).await
}
